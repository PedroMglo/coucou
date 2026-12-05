//! Task journal operations of the chat library (fork-only).

use super::*;

impl Chat {
    /// An explicit task resume selects and reserves its original dialogue in
    /// one transaction. A journal row is not the currently selected conversation.
    pub fn reserve_task_resume(&self,id:&str)->Result<(crate::assistant_tasks::Task,ConversationReservation,bool),String>{
        if self.admission.is_some()||self.disk_error{return Err("Não foi possível reservar a retoma na biblioteca local.".into());}
        let mut all=self.inner.lock().unwrap();self.flush_pending(&mut all)?;
        let mut matching=all.pets.values().flat_map(|c|c.tasks.iter()).filter(|task|task.id==id);
        let task=matching.next().cloned().ok_or("A tarefa já não está no histórico local.")?;
        if matching.next().is_some(){return Err("O identificador da tarefa é ambíguo. A retoma foi recusada.".into());}
        crate::pet_config::require_inference_provider(&task.provider)?;
        #[cfg(target_os="linux")]if let Some(history)=&self.restored_history{crate::pet_data::bootstrap::write_allowed().map_err(|_|"O perfil de dados está indisponível.")?;history.task_allowed(&task.provider,&task.id,task.conversation_id.as_deref(),task.session_id.as_deref()).map_err(|_|crate::pet_data::restored_history::NOTICE.to_string())?;}
        task.resume_prompt()?;
        let provider=task.provider.clone();
        if all.pets.get(&provider).is_some_and(Conversation::busy){return Err(BUSY_ERROR.into());}
        let mut next=all.clone();let mut changed=false;
        let origin=if task.conversation_id.is_some()||task.session_id.is_some(){
            // A saved logical origin is authoritative. Only legacy rows without
            // it may infer their conversation from a confirmed native session.
            let matches_origin=|id:&str,session:Option<&CliSession>|match task.conversation_id.as_deref(){
                Some(origin)=>id==origin,
                None=>task.session_id.as_deref().is_some_and(|native|session.is_some_and(|s|s.id==native)),
            };
            let mut origins=Vec::new();
            if let Some(c)=next.pets.get(&provider).filter(|c|matches_origin(&c.id,c.session.as_ref())){origins.push(c.id.clone());}
            if let Some(archives)=next.archives.get(&provider){origins.extend(archives.iter().filter(|c|matches_origin(&c.id,c.session.as_ref())).map(|c|c.id.clone()));}
            if origins.len()!=1{return Err("Não foi possível identificar uma única conversa de origem desta tarefa. A conversa atual foi preservada.".into());}
            Some(origins.remove(0))
        }else{None};
        if let Some(target)=origin.as_deref(){
            if next.pets.get(&provider).is_none_or(|c|c.id!=target){
                let list=next.archives.get_mut(&provider).unwrap();
                let at=list.iter().position(|c|c.id==target).unwrap();let saved=list.remove(at);
                self.archive(&mut next,&provider)?;
                let tasks=next.pets.get_mut(&provider).map(|c|std::mem::take(&mut c.tasks)).unwrap_or_default();
                let mut restored=Conversation::from_saved(saved);restored.tasks=tasks;
                next.pets.insert(provider.clone(),restored);changed=true;
            }
        }else{
            // Legacy rows with neither logical nor native origin start clean;
            // they must never inherit a different task's public context.
            self.archive(&mut next,&provider)?;
            let tasks=next.pets.get_mut(&provider).map(|c|std::mem::take(&mut c.tasks)).unwrap_or_default();
            let mut fresh=Conversation{tasks,..Default::default()};fresh.identify();
            next.pets.insert(provider.clone(),fresh);changed=true;
        }
        let cancel=Arc::new(AtomicBool::new(false));let resource=self.resources.acquire(&provider,cancel.clone(),None).map_err(|_|BUSY_ERROR.to_owned())?;
        next.next+=1;let epoch=next.next;
        let c=next.pets.get_mut(&provider).unwrap();c.identify();c.epoch=epoch;c.turn_cancel=None;c.live_text.clear();c.live_query.clear();c.live_sent=None;
        let ticket=Arc::new(AdmissionTicket{provider,id:c.id.clone(),epoch,cancel,bound:AtomicBool::new(false),resource:Arc::downgrade(&resource)});c.resource=Some(resource.clone());
        c.pending=Some(ticket.clone());
        if changed{self.persist_checked(&next)?;}
        *all=next;
        Ok((task,ConversationReservation{chat:self.clone(),ticket,app:None,_resource:Some(resource)},changed))
    }

    /// Public origin for the Mochi channel; never inferred from an external hook.
    pub fn public_origin(&self,provider:&str)->String {
        let all=self.inner.lock().unwrap();
        Self::task_origin(all.pets.get(provider).and_then(|c|c.tasks.last()))
    }
    pub(super) fn task_origin(task:Option<&crate::assistant_tasks::Task>)->String{
        let Some(task)=task else{return "Mochi".into()};
        let title=task.query.lines().next().unwrap_or("").chars().take(64).collect::<String>();
        let id=task.session_id.as_deref().map(|s|format!(" · #{}",s.chars().take(8).collect::<String>())).unwrap_or_default();
        format!("Mochi · {title}{id} · {}",task.cwd)
    }

    pub fn tasks(&self)->Vec<crate::assistant_tasks::Task> {
        let all=self.inner.lock().unwrap();let mut tasks:Vec<_>=all.pets.values().flat_map(|c|c.tasks.clone()).collect();tasks.sort_by_key(|t|std::cmp::Reverse(t.updated));tasks
    }

    /// Only an exact, currently owned CLI session can redirect a hook to a pet.
    /// A different external CLI conversation keeps its own identity and controls.
    pub fn hook_owner(&self,backend:&str,session:&str)->Option<String> {
        self.hook_turn(backend,session).map(|t|t.provider)
    }
    fn hook_turn(&self,backend:&str,session:&str)->Option<Turn> {
        if session.is_empty() {return None;}
        let all=self.inner.lock().unwrap();let mut matches=all.pets.iter().filter(|(_,c)|hook_session_matches(c,backend,session));
        let(provider,c)=matches.next()?;if matches.next().is_some(){return None;}
        Some(Turn{resource:c.resource.as_ref().map(Arc::downgrade).unwrap_or_default(),epoch:c.epoch,provider:provider.clone(),first:false,history:Vec::new(),session:c.session.clone(),cancel:c.active.as_ref().unwrap().clone()})
    }
    pub(crate)fn hook_binding(&self,backend:&str,session:&str)->Option<HookBinding>{
        let turn=self.hook_turn(backend,session)?;let binding=HookBinding{state:Arc::downgrade(&self.inner),turn,backend:backend.into(),native_session:session.into()};binding.current().then_some(binding)
    }
    pub(crate)fn hook_activity_bound(&self,binding:&HookBinding,phase:&str)->bool{
        if !std::sync::Weak::ptr_eq(&binding.state,&Arc::downgrade(&self.inner))||!binding.current(){return false;}
        self.task_update(&binding.turn,phase,"")
    }
    pub fn start_task(&self,turn:&Turn,query:&str,cwd:&str,backend:&str,model:&str,resume_from:Option<&str>)->Result<(),String> {
        self.start_task_inner(turn,query,cwd,backend,model,resume_from,None)
    }
    pub(crate) fn start_local_task(&self,turn:&Turn,query:&str,cwd:&str,model:&str,resume_from:Option<&str>,effort:Option<&str>)->Result<(),String>{
        self.start_task_inner(turn,query,cwd,"ollama",model,resume_from,effort)
    }
    #[allow(clippy::too_many_arguments)]
    fn start_task_inner(&self,turn:&Turn,query:&str,cwd:&str,backend:&str,model:&str,resume_from:Option<&str>,local_effort:Option<&str>)->Result<(),String>{
        let mut all=self.inner.lock().unwrap();let mut next=all.clone();
        let c=next.pets.get_mut(&turn.provider).filter(|c|c.epoch==turn.epoch&&!turn.cancel.load(Ordering::Acquire)&&c.turn_cancel.as_ref().is_some_and(|f|Arc::ptr_eq(f,&turn.cancel)))
            .ok_or("O pedido já não pertence ao turno ativo desta conversa.")?;
        c.identify();
        let mut task=crate::assistant_tasks::Task::new(&turn.provider,query,cwd,backend,model,turn.epoch);
        // Record the stable public dialogue before any native startup. Native
        // session identity is confirmed separately by remember_session.
        task.conversation_id=Some(c.id.clone());
        task.local_reasoning_effort=local_effort.map(str::to_owned);
        if backend=="ollama"&&!task.valid(){return Err("Perfil de execução local inválido.".into());}
        if let Some(id)=resume_from {
            let parent=c.tasks.iter_mut().find(|t|t.id==id && matches!(t.phase.as_str(),"interrupted"|"stopped"|"failed"))
                .ok_or("A tarefa original já não está disponível para retomar.")?;
            task.query=parent.query.clone();task.resumes=Some(parent.id.clone());parent.resumed_by=Some(task.id.clone());parent.update("resumed","");
        }
        let original=resume_from.and_then(|id|c.request_history.iter().find(|r|r.task_id==id)).map(|r|r.query.clone()).unwrap_or_else(||task.query.clone());
        c.request_history.push(RequestRecord::captured(&task,&c.id,c.request_history.len() as u64+1,c.plain.len(),&original));
        if let Some(record)=c.attachment_record(turn.epoch){
            if record.task_id.as_ref().is_some_and(|id|id!=&task.id){return Err("O turno dos anexos já pertence a outra tarefa.".into());}
            record.task_id=Some(task.id.clone());
        }
        c.task_notice_id=Some(task.id.clone());
        c.updated=crate::assistant_memory::now();
        c.tasks.push(task);
        c.observability_task_epoch=Some(turn.epoch);
        if c.tasks.len()>10 {c.tasks.drain(..c.tasks.len()-10);}
        c.task_saved=Some(std::time::Instant::now());
        let retained=c.tasks.iter().map(|task|task.id.clone()).collect::<std::collections::HashSet<_>>();
        if let Some(archives)=next.archives.get_mut(&turn.provider){for saved in archives {
            if saved.task_notice_id.as_ref().is_some_and(|id|!retained.contains(id)){saved.task_notice_id=None;}
        }}
        self.persist_checked(&next)?;*all=next;Ok(())
    }

    pub fn task_update(&self,turn:&Turn,phase:&str,message:&str)->bool {
        let mut all=self.inner.lock().unwrap();
        let Some(c)=all.pets.get_mut(&turn.provider).filter(|c|c.epoch==turn.epoch) else{return false};
        let flush=c.task_saved.is_none_or(|at|at.elapsed()>=std::time::Duration::from_secs(1));
        let Some(task)=c.tasks.last_mut() else{return false};
        if task.terminal() || (turn.cancel.load(Ordering::Relaxed)&&!matches!(phase,"stopping"|"stopped"|"failed")){return false;}
        let changed=task.phase!=phase;task.update(phase,message);
        record_terminal(&mut c.request_history,task,None);
        let terminal=crate::attachment_history::Phase::terminal(&task.phase);let task_updated=task.updated;let task_terminal=task.terminal();
        if let Some(phase)=terminal{if let Some(record)=c.attachment_record(turn.epoch){record.finish(phase,None);}}
        if task_terminal{c.updated=task_updated;}
        let urgent=task_terminal || matches!(phase,"approval"|"question");
        if flush || urgent {
            c.task_saved=Some(std::time::Instant::now());
            if let Err(error)=self.persist_checked(&all){if let Some(c)=all.pets.get_mut(&turn.provider){c.save_error=Some(format!("{error} O estado do pedido permanece em memória. Corrige a gravação antes de continuar."));}}
        }
        changed || flush || urgent
    }

    pub fn cancel_task(&self,id:&str)->bool {
        let mut all=self.inner.lock().unwrap();
        for c in all.pets.values_mut() {
            if let Some(task)=c.tasks.last_mut().filter(|t|t.id==id && !t.terminal()) {
                if let Some(active)=&c.active {active.store(true,Ordering::Relaxed);task.update("stopping","");self.persist(&all);return true;}
            }
        }
        false
    }
}
