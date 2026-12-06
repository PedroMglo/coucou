use super::*;
#[path="peer_round_review_tests.rs"]mod peer_round_review_tests;
#[path="peer_round_writer_tests.rs"]mod peer_round_writer_tests;
use crate::pet_runtime::{admission_tests::{Fixture,evidence,budget},admission::Review,authority_tests::root,model::*};
use std::{io::{Read,Write},net::TcpListener,thread};
use serde_json::{json,Value};
fn setup(provider:&str)->(Fixture,Authority,Record,Pending,Owned,Chat){setup_with_fence(provider,Arc::new(|_,_,_|Validity::Current))}
fn setup_with_fence(provider:&str,fence:Fence)->(Fixture,Authority,Record,Pending,Owned,Chat){
 let f=Fixture::new();let a=Authority::ensure(&root(&f)).unwrap();let draft=f.goal(provider);let now=crate::assistant_memory::now()-100;let mut limits=budget();limits.deadline_at=now+60_000;
 let approved=Review::prepare(&draft,evidence(&draft,now),limits,"queue".into(),nonce().unwrap(),now).unwrap().approve(&draft,evidence(&draft,now+1),now+1).unwrap();let cert=a.certify(&approved,&draft,now+2).unwrap();let queued=f.store().enqueue_certified(&cert,now+3).unwrap().record;
 let main=Chat::persistent(f.path.join("live-main.json"));let controller=Controller::new().unwrap();let pending=controller.prepare(&queued,&root(&f),&f.path.join("contexts"),&main,&evidence(&queued,now+4),"claim".into(),now+4,fence).unwrap();let(receipt,owned)=pending.claim(&f.store(),&a,&evidence(&queued,now+5),now+5).unwrap();(f,a,receipt.record,pending,owned.unwrap(),main)
}
fn body()->Value{json!({"model":"fixture-free","messages":[{"role":"user","content":"Original complete intent"}],"stream":true})}
pub(in crate::pet_runtime)fn ledger(f:&Fixture,g:&Record)->Value{serde_json::from_slice::<Value>(&std::fs::read(root(f).join(format!("{}.json",g.admissions[0].spec.decision_id))).unwrap()).unwrap()["body"]["budgetUsage"].clone()}
// Keep large driver futures on the heap before entering Tokio; otherwise this
// test-only forwarding frame retains an extra inline copy on its 2 MiB stack.
pub(in crate::pet_runtime)fn run<T>(future:impl std::future::Future<Output=T>)->T{tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(Box::pin(future))}
pub(in crate::pet_runtime)fn local_metadata()->Value{json!({"model_info":{"general.architecture":"synthetic","synthetic.context_length":65536},"capabilities":["completion"]})}
fn fixture(responses:Vec<(&'static str,String)>)->(crate::local_chat::Server,thread::JoinHandle<Vec<(String,Value)>>){fixture_with_hook(responses,|_|{})}
pub(in crate::pet_runtime)fn fixture_with_hook(responses:Vec<(&'static str,String)>,hook:impl FnMut(&str)+Send+'static)->(crate::local_chat::Server,thread::JoinHandle<Vec<(String,Value)>>){
 fixture_with_start(responses,hook,None)
}
fn fixture_armed(responses:Vec<(&'static str,String)>)->(crate::local_chat::Server,std::sync::mpsc::Sender<()>,thread::JoinHandle<Vec<(String,Value)>>){
 let(start,wait)=std::sync::mpsc::channel();let(server,worker)=fixture_with_start(responses,|_|{},Some(wait));(server,start,worker)
}
fn fixture_with_start(responses:Vec<(&'static str,String)>,hook:impl FnMut(&str)+Send+'static,start:Option<std::sync::mpsc::Receiver<()>>)->(crate::local_chat::Server,thread::JoinHandle<Vec<(String,Value)>>){fixture_with_deadline(responses,hook,start,None,false)}
// These fixtures run durable goal transitions between requests. Give each
// request its own bounded wait so disk latency does not close the listener.
pub(in crate::pet_runtime)fn fixture_with_hook_idle(responses:Vec<(&'static str,String)>,hook:impl FnMut(&str)+Send+'static)->(crate::local_chat::Server,thread::JoinHandle<Vec<(String,Value)>>){fixture_with_deadline(responses,hook,None,Some(Duration::from_secs(45)),false)}
pub(in crate::pet_runtime)fn fixture_with_hook_disconnect(responses:Vec<(&'static str,String)>,hook:impl FnMut(&str)+Send+'static)->(crate::local_chat::Server,thread::JoinHandle<Vec<(String,Value)>>){fixture_with_deadline(responses,hook,None,Some(Duration::from_secs(45)),true)}
fn fixture_with_deadline(responses:Vec<(&'static str,String)>,mut hook:impl FnMut(&str)+Send+'static,start:Option<std::sync::mpsc::Receiver<()>>,phase_timeout:Option<Duration>,allow_disconnect:bool)->(crate::local_chat::Server,thread::JoinHandle<Vec<(String,Value)>>){
 let listener=TcpListener::bind("127.0.0.1:0").unwrap();listener.set_nonblocking(true).unwrap();let port=listener.local_addr().unwrap().port();
 let cached_context=responses.first().is_some_and(|(kind,_)|*kind=="text/event-stream");
 let worker=thread::spawn(move||{let mut requests=vec![];
  // Native preparation/decisions/effects do not consume a synthetic server's
  // IO deadline. A dropped armer (e.g. test panic) releases this worker too.
  if start.is_some_and(|s|s.recv().is_err()){return requests;}
  let until=Instant::now()+Duration::from_secs(4);
  for(typ,response)in responses{
   let until=phase_timeout.map(|d|Instant::now()+d).unwrap_or(until);
   let mut socket=loop{match listener.accept(){Ok((s,_))=>break s,Err(e)if e.kind()==std::io::ErrorKind::WouldBlock=>{if Instant::now()>=until{return requests;}thread::sleep(Duration::from_millis(2));},Err(e)=>panic!("fixture accept: {e}")}};
   socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();let mut data=vec![];let mut chunk=[0u8;4096];let header;
   loop{let n=socket.read(&mut chunk).unwrap();assert!(n>0);data.extend_from_slice(&chunk[..n]);assert!(data.len()<512*1024);if let Some(end)=data.windows(4).position(|w|w==b"\r\n\r\n"){header=end+4;break;}}
   let headers=String::from_utf8_lossy(&data[..header]);let path=headers.lines().next().unwrap().split_whitespace().nth(1).unwrap().to_owned();let len=headers.lines().find_map(|l|l.to_ascii_lowercase().strip_prefix("content-length:").map(|n|n.trim().parse::<usize>().unwrap())).unwrap_or(0);
   while data.len()-header<len{let n=socket.read(&mut chunk).unwrap();assert!(n>0);data.extend_from_slice(&chunk[..n]);}
   hook(&path);let native=path=="/api/chat";let request:Value=if len==0{Value::Null}else{serde_json::from_slice(&data[header..header+len]).unwrap()};let response=if native&&typ=="text/event-stream"{native_fixture_stream(&response,request["model"].as_str().unwrap())}else{response};requests.push((path,request));
   if typ=="redirect"{write!(socket,"HTTP/1.1 302 Found\r\nLocation: {response}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();continue;}
   if let Err(error)=write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: {typ}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()){
    // Only callers explicitly testing cancellation may accept a peer that
    // disconnected after its complete request and the revocation hook.
    assert!(allow_disconnect&&typ=="text/event-stream"&&matches!(error.kind(),std::io::ErrorKind::BrokenPipe|std::io::ErrorKind::ConnectionReset|std::io::ErrorKind::ConnectionAborted),"fixture response: {error}");
   }
  }requests
 });
 let server=crate::local_chat::Server{id:"ollama",name:"Synthetic fixture",url:format!("http://127.0.0.1:{port}"),key:None};if cached_context{let ticket=crate::pet_capabilities::begin_local(&server.url,"fixture-free");crate::pet_capabilities::finish_local(ticket,Some(&local_metadata()));}(server,worker)
}
pub(in crate::pet_runtime)fn stream(text:&str,done:bool)->String{format!("data: {}\n\n{}",json!({"choices":[{"delta":{"content":text}}]}),if done{"data: [DONE]\n\n"}else{""})}

fn planning_config()->crate::pet_config::Configuration {let mut c=crate::pet_config::defaults();c.pets.get_mut("ai_ollama").unwrap().permissions.get_or_insert_default().music=true;c}

fn lmstudio_metadata()->Value{json!({"models":[{"type":"llm","key":"fixture-free","publisher":"private-fixture","format":"gguf","size_bytes":1,"loaded_instances":[]}]})}
fn lmstudio_config()->crate::pet_config::Configuration{let mut c=crate::pet_config::defaults();let p=c.pets.get_mut("ai_lmstudio").unwrap();p.provider="lmstudio".into();p.permissions.get_or_insert_default().music=true;c}
fn lmstudio_evidence(g:&Record,server:&crate::local_chat::Server,metadata:&Value,now:u64)->crate::pet_runtime::admission::Evidence{
 let mut descriptor=crate::pet_runtime::admission_tests::descriptor(g,now);descriptor.binding.engine_binding=Some(crate::local_chat::lmstudio::Catalog::parse(server,metadata).unwrap().binding("fixture-free").unwrap());
 crate::pet_runtime::admission::Evidence::observe(g,&descriptor,"a".repeat(64),now,false,false).unwrap()
}
fn setup_lmstudio(server:&crate::local_chat::Server,metadata:&Value)->(Fixture,Authority,Record,Pending,Owned,Chat){
 setup_lmstudio_mode(server,metadata,false)
}
fn setup_lmstudio_planning(server:&crate::local_chat::Server,metadata:&Value)->(Fixture,Authority,Record,Pending,Owned,Chat){setup_lmstudio_mode(server,metadata,true)}
fn setup_lmstudio_mode(server:&crate::local_chat::Server,metadata:&Value,planning:bool)->(Fixture,Authority,Record,Pending,Owned,Chat){
 let f=Fixture::new();let authority=Authority::ensure(&root(&f)).unwrap();let draft=f.goal("lmstudio");let now=crate::assistant_memory::now()-100;let mut limits=budget();limits.deadline_at=now+60_000;limits.payment=crate::pet_runtime::admission::Payment::LocalOnly;
 let evidence=lmstudio_evidence(&draft,server,metadata,now);let request="queue-lmstudio".into();let decision=nonce().unwrap();
 let review=if planning{Review::prepare_planning(&draft,evidence,limits,crate::pet_runtime::planning::Limits{max_rounds:3,max_steps:2,max_output_bytes:2048,no_progress_limit:2},&lmstudio_config(),request,decision,now)}else{Review::prepare(&draft,evidence,limits,request,decision,now)}.unwrap();
 let approved=review.approve(&draft,lmstudio_evidence(&draft,server,metadata,now+1),now+1).unwrap();
 let cert=authority.certify(&approved,&draft,now+2).unwrap();let queued=f.store().enqueue_certified(&cert,now+3).unwrap().record;let main=Chat::persistent(f.path.join("live-main.json"));let controller=Controller::new().unwrap();
 let goals=f.path.join("goals");let path=root(&f);let pet=queued.spec.owner.pet_id.clone();let id=queued.id.clone();
 let fence=Arc::new(move|lease:&crate::pet_runtime::leases::Lease,_:&crate::pet_resources::Hold,mode:Validation<'_>|{let g=if let Validation::Commit(g)=mode{g.clone()}else{match Store::existing_verified(&goals,&path).ok().flatten().and_then(|s|s.read(&id,&pet).ok()){Some(g)=>g,None=>return Validity::Unknown}};if g.state==State::Leased&&g.admissions.last().and_then(|a|a.lease.as_ref())==Some(lease)&&g.execution_context.as_ref().is_some_and(|c|c.conversation_id==lease.conversation_id){Validity::Current}else{Validity::Changed}});
 let pending=controller.prepare(&queued,&root(&f),&f.path.join("contexts"),&main,&lmstudio_evidence(&queued,server,metadata,now+4),"claim-lmstudio".into(),now+4,fence).unwrap();
 let(receipt,owned)=pending.claim(&f.store(),&authority,&lmstudio_evidence(&queued,server,metadata,now+5),now+5).unwrap();(f,authority,receipt.record,pending,owned.unwrap(),main)
}
#[test]fn lmstudio_owned_response_uses_native_metadata_exact_model_and_one_durable_attempt(){
 let metadata=lmstudio_metadata();let(mut server,http)=fixture(vec![("application/json",metadata.to_string()),("text/event-stream",stream("Independent LM Studio response",true))]);server.id="lmstudio";
 let(f,_a,goal,_pending,owner,_main)=setup_lmstudio(&server,&metadata);let config=lmstudio_config();
 assert_eq!(run(owner.respond_once(None,&goal,&server,"lmstudio-original-request",&config)).unwrap(),"Independent LM Studio response");
 let requests=http.join().unwrap();assert_eq!(requests.len(),2);assert_eq!(requests[0],("/api/v1/models".into(),Value::Null));assert_eq!(requests[1].0,"/v1/chat/completions");assert_eq!(requests[1].1["model"],"fixture-free");assert!(requests[1].1.get("tools").is_none());
 let prior=ledger(&f,&goal);assert_eq!(prior["attempts"].as_array().unwrap().len(),1);assert_eq!(prior["attempts"][0]["phase"],"settled");assert_eq!(goal.admissions[0].spec.owner.pet_id,"ai_lmstudio");assert!(goal.admissions[0].spec.engine_binding.is_some());
 server.url="http://127.0.0.1:1".into();assert_eq!(run(owner.respond_once(None,&goal,&server,"lmstudio-original-request",&config)).unwrap(),"Independent LM Studio response");assert_eq!(ledger(&f,&goal),prior);assert_eq!(owner.workers(),0);
}
#[test]fn lmstudio_model_change_before_inference_preserves_original_consent_without_charging_a_call(){
 let original=lmstudio_metadata();let mut changed=original.clone();changed["models"][0]["size_bytes"]=json!(2);let(mut server,http)=fixture(vec![("application/json",changed.to_string())]);server.id="lmstudio";
 let(f,_a,goal,_pending,owner,_main)=setup_lmstudio(&server,&original);let path=root(&f).join(format!("{}.json",goal.admissions[0].spec.decision_id));let bytes=std::fs::read(&path).unwrap();
 assert!(run(owner.respond_once(None,&goal,&server,"changed-native-model",&lmstudio_config())).unwrap_err().contains("identidade"));
 let requests=http.join().unwrap();assert_eq!(requests.len(),1);assert_eq!(requests[0].0,"/api/v1/models");assert_eq!(std::fs::read(path).unwrap(),bytes);assert!(ledger(&f,&goal).is_null());assert_eq!(owner.workers(),0);assert_eq!(f.store().read(&goal.id,"ai_lmstudio").unwrap().revision,goal.revision);
}
#[test]fn lmstudio_review_cannot_inherit_a_different_endpoint_credential_or_native_model(){
 let f=Fixture::new();let goal=f.goal("lmstudio");let server=crate::local_chat::Server{id:"lmstudio",name:"Private fixture",url:"http://127.0.0.1:1234".into(),key:None};let source=lmstudio_metadata();
 for mode in 0..3{let mut limits=budget();limits.payment=crate::pet_runtime::admission::Payment::LocalOnly;let review=Review::prepare(&goal,lmstudio_evidence(&goal,&server,&source,100_002),limits,format!("review-{mode}"),nonce().unwrap(),100_002).unwrap();let mut target=crate::local_chat::Server{id:"lmstudio",name:"Private fixture",url:server.url.clone(),key:None};let mut metadata=source.clone();
  match mode{0=>target.url="http://127.0.0.1:1235".into(),1=>target.key=Some("synthetic-private-credential".into()),_=>metadata["models"][0]["size_bytes"]=json!(2)};
  assert!(matches!(review.approve(&goal,lmstudio_evidence(&goal,&target,&metadata,100_003),100_003),Err(crate::pet_runtime::admission::Denial::RevisionChanged)));
 }
 let descriptor=crate::pet_runtime::admission_tests::descriptor(&goal,100_002);assert!(matches!(crate::pet_runtime::admission::Evidence::observe(&goal,&descriptor,"a".repeat(64),100_002,false,false),Err(crate::pet_runtime::admission::Denial::ModelUnresolved)));assert!(goal.admissions.is_empty());
}
#[test]fn lmstudio_review_cache_never_reuses_an_old_engine_quote_even_with_the_same_descriptor_revision(){
 let f=Fixture::new();let goal=f.goal("lmstudio");let source=lmstudio_metadata();let server=crate::local_chat::Server{id:"lmstudio",name:"Private quote fixture",url:"http://127.0.0.1:1234".into(),key:None};let mut limits=budget();limits.payment=crate::pet_runtime::admission::Payment::LocalOnly;
 let review=|metadata:&Value,at|Review::prepare(&goal,lmstudio_evidence(&goal,&server,metadata,at),limits.clone(),"same-original-quote".into(),nonce().unwrap(),at).unwrap();
 let mut cache=crate::pet_runtime::admission_review::Reviews::default();let ticket=cache.insert(&cache.origin_for_test("native-window"),review(&source,100_002),nonce().unwrap(),100_002).unwrap();
 let mut changed=source.clone();changed["models"][0]["size_bytes"]=json!(2);assert!(matches!(cache.insert(&cache.origin_for_test("native-window"),review(&changed,100_003),nonce().unwrap(),100_003),Err(model::Error::Conflict)));
 let same=cache.insert(&cache.origin_for_test("native-window"),review(&source,100_004),nonce().unwrap(),100_004).unwrap();assert_eq!(same.token,ticket.token);assert_eq!(same.proposal.engine_binding,ticket.proposal.engine_binding);assert_eq!(same.proposal.expires_at,ticket.proposal.expires_at);assert!(f.store().read(&goal.id,"ai_lmstudio").unwrap().admissions.is_empty());
}

#[test]fn a_real_shared_reader_before_model_send_keeps_one_native_attempt_and_one_inference_request(){
 use std::{fs::OpenOptions,os::fd::AsRawFd};
 let(f,_a,g,_pending,owner,_main)=setup_planning();let path=root(&f).join(".catalog.lock");let release=Arc::new(Mutex::new(None));let released=release.clone();
 let text=crate::pet_runtime::planning_tests::output().to_string();
 let(server,http)=fixture_with_hook(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream(&text,true))],move|route|if route=="/api/show"{
  let lock=OpenOptions::new().read(true).write(true).open(&path).unwrap();assert_eq!(unsafe{libc::flock(lock.as_raw_fd(),libc::LOCK_SH|libc::LOCK_NB)},0);
  *released.lock().unwrap()=Some(thread::spawn(move||{thread::sleep(Duration::from_millis(150));drop(lock);}));
 });
 let lease=owner.lease().clone();let result=run(owner.plan_once(None,&g,&server,"wait-original-attempt",&planning_config())).unwrap();assert_eq!(result.body.outcome.kind(),crate::pet_runtime::planning_output::Kind::Plan);
 release.lock().unwrap().take().unwrap().join().unwrap();let requests=http.join().unwrap();assert_eq!(requests.iter().filter(|r|r.0=="/api/chat").count(),1);assert_eq!(requests.len(),2);assert_eq!(owner.lease(),&lease);assert_eq!(owner.workers(),0);
 let usage=ledger(&f,&g);assert_eq!(usage["attempts"].as_array().unwrap().len(),1);assert_eq!(usage["attempts"][0]["requestId"],"wait-original-attempt");assert_eq!(usage["attempts"][0]["phase"],"settled");assert_eq!(usage["attempts"][0]["id"],result.body.attempt_id);
}

#[test]fn stop_during_the_same_pre_send_budget_wait_never_sends_inference_or_starts_an_attempt(){
 use std::{fs::OpenOptions,os::fd::AsRawFd};
 let(f,_a,g,_pending,owner,_main)=setup_planning();let path=root(&f).join(".catalog.lock");let lease=owner.lease().clone();let stop=lease.clone();let release=Arc::new(Mutex::new(None));let released=release.clone();
 let(server,http)=fixture_with_hook(vec![("application/json",local_metadata().to_string())],move|route|if route=="/api/show"{
  let lock=OpenOptions::new().read(true).write(true).open(&path).unwrap();assert_eq!(unsafe{libc::flock(lock.as_raw_fd(),libc::LOCK_SH|libc::LOCK_NB)},0);let stop=stop.clone();
  *released.lock().unwrap()=Some(thread::spawn(move||{thread::sleep(Duration::from_millis(50));signal_stop(&stop);thread::sleep(Duration::from_millis(100));drop(lock);}));
 });
 assert!(run(owner.plan_once(None,&g,&server,"stop-wait-original-attempt",&planning_config())).is_err());release.lock().unwrap().take().unwrap().join().unwrap();let requests=http.join().unwrap();assert_eq!(requests.len(),1);assert_eq!(requests[0].0,"/api/show");assert_eq!(owner.lease(),&lease);assert_eq!(owner.workers(),0);let usage=ledger(&f,&g);assert!(usage.is_null()||usage["attempts"].as_array().is_some_and(|rows|rows.is_empty()));
}
pub(in crate::pet_runtime)fn setup_planning()->(Fixture,Authority,Record,Pending,Owned,Chat) {
 let f=Fixture::new();let a=Authority::ensure(&root(&f)).unwrap();let draft=f.goal("ollama");let now=crate::assistant_memory::now()-100;
 let mut budget=budget();budget.deadline_at=now+60_000;budget.payment=crate::pet_runtime::admission::Payment::LocalOnly;
 let limits=crate::pet_runtime::planning::Limits{max_rounds:3,max_steps:2,max_output_bytes:2048,no_progress_limit:2};
 let approved=Review::prepare_planning(&draft,evidence(&draft,now),budget,limits,&planning_config(),"queue".into(),nonce().unwrap(),now).unwrap().approve(&draft,evidence(&draft,now+1),now+1).unwrap();let cert=a.certify(&approved,&draft,now+2).unwrap();let queued=f.store().enqueue_certified(&cert,now+3).unwrap().record;
 let main=Chat::persistent(f.path.join("live-main.json"));let controller=Controller::new().unwrap();let pending=controller.prepare(&queued,&root(&f),&f.path.join("contexts"),&main,&evidence(&queued,now+4),"claim".into(),now+4,Arc::new(|_,_,_|Validity::Current)).unwrap();let(r,o)=pending.claim(&f.store(),&a,&evidence(&queued,now+5),now+5).unwrap();(f,a,r.record,pending,o.unwrap(),main)
}
#[test]fn native_planning_mode_seals_original_source_and_recovers_without_another_http_call() {
 let(f,a,g,_p,o,_main)=setup_planning();
 let text=json!({"kind":"plan","description":"Pause","steps":[{"description":"Pause","postcondition":"Paused","operation":{"operationId":"spotify.control","version":1,"arguments":{"action":"pause"}}}],"criteria":[{"criterionIndex":0,"predicate":{"kind":"spotifyPlayback","status":"paused"}}]}).to_string();
 let(server,http)=fixture(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream(&text,true))]);
 let e=run(o.plan_once(None,&g,&server,"plan-first",&planning_config())).unwrap();assert_eq!(e.body.source.record_hash,model::fingerprint(&g).unwrap());assert_eq!(e.body.outcome.kind(),crate::pet_runtime::planning_output::Kind::Plan);
 let again=run(o.plan_once(None,&g,&server,"plan-first",&planning_config())).unwrap();assert_eq!(serde_json::to_value(&e).unwrap(),serde_json::to_value(&again).unwrap());
 let requests=http.join().unwrap();assert_eq!(requests.len(),2);assert_eq!(requests[0].0,"/api/show");assert!(requests[1].1.get("tools").is_none());
 let prompt=requests[1].1["messages"].as_array().unwrap().iter().filter_map(|m|m["content"].as_str()).collect::<Vec<_>>().join("\n");assert!(prompt.contains("SpotifyTransportV1")||prompt.contains("spotifyTransportV1"));assert!(prompt.contains("Original complete intent"));assert!(prompt.contains("maxRounds"));assert!(prompt.contains("effectsAuthorized"));
 let rows=ledger(&f,&g);assert_eq!(rows["attempts"].as_array().unwrap().len(),1);assert_eq!(rows["attempts"][0]["phase"],"settled");assert!(rows["attempts"][0]["outputReserved"].as_u64().unwrap()<=2048);
 a.verify_planning_output(&g.admissions[0].spec,g.admissions[0].proof.as_ref().unwrap(),&e).unwrap();assert_eq!(o.workers(),0);assert_eq!(f.store().read(&g.id,"ai_ollama").unwrap().revision,g.revision);
}
#[test]fn text_and_planning_consents_cannot_exchange_native_writer_modes() {
 let(_f,_a,g,_p,o,_)=setup_planning();let(server,http)=fixture(vec![]);assert!(o.prepare_model("wrong",&g,100,crate::assistant_memory::now()).is_err());assert!(run(o.respond_once(None,&g,&server,"wrong",&planning_config())).is_err());assert!(http.join().unwrap().is_empty());
 let(_f,_a,g,_p,o,_)=setup("ollama");let(server,http)=fixture(vec![]);assert!(o.prepare_planning_model("wrong",&g,crate::assistant_memory::now()).is_err());assert!(run(o.plan_once(None,&g,&server,"wrong",&planning_config())).is_err());assert!(http.join().unwrap().is_empty());
}
#[test]fn bounded_invalid_plans_consume_original_rounds_and_stop_without_canonical_mutation() {
 let(f,_a,g,_p,o,_)=setup_planning();let text="unsupported output";
 let(server,http)=fixture(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream(text,true)),("application/json",local_metadata().to_string()),("text/event-stream",stream(text,true))]);
 let mut raced_context=None;
 for request in ["invalid-1","invalid-2"] {let e=run(o.plan_once(None,&g,&server,request,&planning_config())).unwrap();assert_eq!(e.body.outcome.kind(),crate::pet_runtime::planning_output::Kind::Invalid);
  if request=="invalid-1"{let a=Authority::existing(&root(&f)).unwrap();let captured=crate::pet_runtime::planning_journal::Request::capture(&g,&g.admissions[0].spec,o.lease(),"invalid-3").unwrap();raced_context=Some(a.planning_context(&g.admissions[0].spec,g.admissions[0].proof.as_ref().unwrap(),o.lease(),captured,crate::assistant_memory::now()).unwrap());}
 }
 let requests=http.join().unwrap();assert_eq!(requests.len(),4);assert_eq!(ledger(&f,&g)["attempts"].as_array().unwrap().len(),2);assert_eq!(f.store().read(&g.id,"ai_ollama").unwrap().revision,g.revision);
 // Eligibility rejects round3 before metadata or model IO; the atomic HTTP
 // boundary independently refuses it even if eligibility raced another caller.
 let(server,http)=fixture(vec![]);assert!(run(o.plan_once(None,&g,&server,"invalid-3",&planning_config())).is_err());assert!(http.join().unwrap().is_empty());
 let call=o.prepare_planning_captured(&g,raced_context.unwrap(),crate::assistant_memory::now()).unwrap();assert!(call.before_send("fixture-free",&body()).is_err());assert_eq!(ledger(&f,&g)["attempts"].as_array().unwrap().len(),2);
}
#[test]fn owned_hold_handoff_uses_one_physical_slot_and_preserves_independent_pet_contexts(){assert!(!crate::pet_config::blueprint("integration_notion").unwrap().features.inference);for provider in ["codex","copilot","antigravity","ollama"]{let(_f,_a,g,_p,o,main)=setup(provider);let call=o.prepare_model("first",&g,100,crate::assistant_memory::now()).unwrap();assert!(main.reserve_conversation(provider,None).is_err());assert_eq!(main.runtime_resources().busy().unwrap().len(),1);assert_eq!(o.workers(),1);drop(call);assert_eq!(o.workers(),0);assert!(o.current(crate::assistant_memory::now()));let next=o.prepare_model("second",&g,100,crate::assistant_memory::now()).unwrap();drop(next);}}
#[test]fn dropping_unstarted_call_does_not_cancel_the_goal_hold_or_create_a_model_attempt(){let(f,_a,g,_p,o,_main)=setup("ollama");let call=o.prepare_model("first",&g,100,crate::assistant_memory::now()).unwrap();drop(call);assert!(o.current(crate::assistant_memory::now()));assert!(ledger(&f,&g).is_null());}
#[test]fn wrong_coordinator_provider_goal_or_conversation_cannot_adopt_a_hold(){let(_f,_a,g,_p,o,_main)=setup("ollama");let chat=&o.live.chat;let foreign=Chat::default().runtime_resources().acquire("ollama",Arc::default(),None).unwrap();assert!(chat.reserve_for_goal("ollama",&o.lease().conversation_id,&g.id,foreign).is_err());assert!(chat.reserve_for_goal("codex",&o.lease().conversation_id,&g.id,o.live.hold.clone()).is_err());assert!(chat.reserve_for_goal("ollama","changed",&g.id,o.live.hold.clone()).is_err());assert!(chat.reserve_for_goal("ollama",&o.lease().conversation_id,"wrong-goal",o.live.hold.clone()).is_err());assert!(o.current(crate::assistant_memory::now()));}
#[test]fn one_typed_call_can_arm_only_once_and_pins_the_actual_request_hash(){let(f,_a,g,_p,o,_main)=setup("ollama");let call=o.prepare_model("first",&g,100,crate::assistant_memory::now()).unwrap();call.before_send("fixture-free",&body()).unwrap();assert!(call.before_send("fixture-free",&body()).is_err());let rows=ledger(&f,&g);assert_eq!(rows["attempts"].as_array().unwrap().len(),1);assert_eq!(rows["attempts"][0]["phase"],"started");assert_eq!(rows["attempts"][0]["inputHash"],model::fingerprint(&(&o.lease().id,"fixture-free",body())).unwrap());call.finish(Some(2)).unwrap();assert_eq!(ledger(&f,&g)["attempts"][0]["acceptedOutput"],2);}
#[test]fn changed_model_or_unapproved_tools_cannot_arm_the_http_boundary(){let(f,_a,g,_p,o,_main)=setup("ollama");let call=o.prepare_model("first",&g,100,crate::assistant_memory::now()).unwrap();assert!(call.before_send("different",&body()).is_err());drop(call);let call=o.prepare_model("second",&g,100,crate::assistant_memory::now()).unwrap();let mut changed=body();changed["tools"]=json!([]);assert!(call.before_send("fixture-free",&changed).is_err());assert!(ledger(&f,&g).is_null());}
#[test]fn stop_invalidates_call_before_io_and_keeps_slot_until_io_guard_is_dropped(){let(_f,_a,g,_p,o,main)=setup("ollama");let call=o.prepare_model("first",&g,100,crate::assistant_memory::now()).unwrap();signal_stop(o.lease());assert!(!call.current());assert!(call.before_send("fixture-free",&body()).is_err());assert!(o.drain(DrainOutcome::Confirmed).is_err());assert!(main.reserve_conversation("ollama",None).is_err());drop(call);assert!(o.drain(DrainOutcome::Uncertain).is_ok());}
#[test]fn stale_or_changed_original_goal_cannot_get_a_writer_channel(){let(_f,_a,g,_p,o,_main)=setup("ollama");let mut changed=g.clone();changed.spec.intent="replacement".into();assert!(o.prepare_model("first",&changed,100,crate::assistant_memory::now()).is_err());changed=g.clone();changed.execution_context.as_mut().unwrap().conversation_id="another".into();assert!(o.prepare_model("second",&changed,100,crate::assistant_memory::now()).is_err());}
#[test]fn real_http_fixture_persists_accounting_and_reply_only_in_private_goal_context(){let(f,_a,g,_p,o,_main)=setup("ollama");let(server,worker)=fixture(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream("<think>private reasoning</think>Hello",true))]);let mut config=crate::pet_config::defaults();config.pets.get_mut("ai_ollama").unwrap().name="Lume".into();let text=run(o.respond_once(None,&g,&server,"respond-one",&config)).unwrap();assert_eq!(text,"Hello");let requests=worker.join().unwrap();assert_eq!(requests.len(),2);assert_eq!(requests[0].0,"/api/show");assert_eq!(requests[1].0,"/api/chat");assert_eq!(requests[1].1["model"],"fixture-free");assert!(requests[1].1["messages"][0]["content"].as_str().unwrap().contains("Lume"));assert!(requests[1].1.get("tools").is_none());let reviewed:Value=serde_json::from_str(requests[1].1["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap()).unwrap();assert_eq!(reviewed["intent"],g.spec.intent);assert_eq!(reviewed["criteria"],json!(g.spec.criteria));assert_eq!(reviewed["toolExecutionAuthorized"],false);let rows=ledger(&f,&g);assert_eq!(rows["attempts"][0]["phase"],"settled");assert_eq!(rows["attempts"][0]["acceptedOutput"],"<think>private reasoning</think>Hello".len());assert!(!f.path.join("live-main.json").exists());assert!(std::fs::read_to_string(f.path.join("contexts").join(&g.id).join("conversation.json")).unwrap().contains("Hello"));assert_eq!(f.store().read(&g.id,"ai_ollama").unwrap().state,State::Leased);assert_eq!(o.workers(),0);assert!(o.current(crate::assistant_memory::now()));}
#[test]fn incomplete_stream_has_no_reply_commit_and_preserves_uncertain_output_reservation(){let(f,_a,g,_p,o,_main)=setup("ollama");let(server,worker)=fixture(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream("Partial",false))]);assert!(run(o.respond_once(None,&g,&server,"respond-one",&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),2);let rows=ledger(&f,&g);assert_eq!(rows["attempts"][0]["phase"],"uncertain");assert!(rows["attempts"][0]["acceptedOutput"].is_null());assert_eq!(rows["attempts"][0]["outputReserved"],4096);}
#[test]fn output_limit_is_checked_before_publishing_a_delta_or_committing_reply(){let(f,_a,g,_p,o,_main)=setup("ollama");let call=o.prepare_model("first",&g,4,crate::assistant_memory::now()).unwrap();let(server,worker)=fixture(vec![("text/event-stream",stream("12345",true))]);let channel=call.reservation.channel();assert!(run(crate::local_chat::send_runtime_once(None,&channel,&server,"fixture-free",g.spec.intent.clone(),g.spec.intent.clone(),&call,&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),1);call.finish(None).unwrap();assert_eq!(ledger(&f,&g)["attempts"][0]["phase"],"uncertain");assert_eq!(ledger(&f,&g)["attempts"][0]["outputReserved"],4);}
#[test]fn cloud_unknown_and_embedding_metadata_cannot_be_promoted_to_local_execution(){for value in [json!({}),json!({"capabilities":["completion"]}),json!({"model_info":{"x":1},"capabilities":["embedding"]}),json!({"model_info":{"x":1},"capabilities":["completion"],"remote_model":"cloud"}),json!({"model_info":{"x":1},"capabilities":["completion"],"remote_host":false})]{assert!(verify_local_model(&value).is_err());}assert!(verify_local_model(&local_metadata()).is_ok());}
#[test]fn native_cli_adapters_refuse_dispatch_without_any_network_or_quota_use(){for provider in ["codex","copilot","antigravity","integration_notion"]{let(f,_a,g,_p,o,_main)=setup(provider);let server=crate::local_chat::Server{id:"ollama",name:"No network",url:"http://127.0.0.1:1".into(),key:None};assert!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).unwrap_err().contains("adaptador"));assert!(ledger(&f,&g).is_null());}}

#[test]fn same_logical_request_retry_recovers_durable_result_without_metadata_or_inference(){let(f,_a,g,_p,o,_main)=setup("ollama");let(server,first)=fixture(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream("Hello",true))]);assert_eq!(run(o.respond_once(None,&g,&server,"same-request",&crate::pet_config::defaults())).unwrap(),"Hello");assert_eq!(first.join().unwrap().len(),2);let server=crate::local_chat::Server{id:"ollama",name:"No network",url:"http://127.0.0.1:1".into(),key:None};assert_eq!(run(o.respond_once(None,&g,&server,"same-request",&crate::pet_config::defaults())).unwrap(),"Hello");assert_eq!(ledger(&f,&g)["attempts"].as_array().unwrap().len(),1);assert_eq!(o.workers(),0);assert!(o.current(crate::assistant_memory::now()));}

#[path="result_tests.rs"]mod result_tests;
#[path="result_sink_tests.rs"]mod result_sink_tests;
#[path="plan_writer_tests.rs"]mod plan_writer_tests;
#[test]fn remote_native_model_metadata_blocks_inference_before_any_budget_charge(){let(f,_a,g,_p,o,_main)=setup("ollama");let mut cloud=local_metadata();cloud["remote_model"]="cloud".into();let(server,worker)=fixture(vec![("application/json",cloud.to_string())]);assert!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),1);assert!(ledger(&f,&g).is_null());assert_eq!(o.workers(),0);}

#[test]fn metadata_redirect_cannot_escape_the_approved_local_endpoint(){let(f,_a,g,_p,o,_main)=setup("ollama");let remote=TcpListener::bind("127.0.0.1:0").unwrap();remote.set_nonblocking(true).unwrap();let(server,worker)=fixture(vec![("redirect",format!("http://{}/escaped",remote.local_addr().unwrap()))]);assert!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),1);assert!(remote.accept().is_err());assert!(ledger(&f,&g).is_null());}
#[test]fn model_redirect_is_not_followed_and_keeps_an_uncertain_attempt(){let(f,_a,g,_p,o,_main)=setup("ollama");let remote=TcpListener::bind("127.0.0.1:0").unwrap();remote.set_nonblocking(true).unwrap();let(server,worker)=fixture(vec![("application/json",local_metadata().to_string()),("redirect",format!("http://{}/escaped",remote.local_addr().unwrap()))]);assert!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),2);assert!(remote.accept().is_err());assert_eq!(ledger(&f,&g)["attempts"][0]["phase"],"uncertain");}
#[test]fn content_after_protocol_end_is_not_a_complete_goal_response(){let(f,_a,g,_p,o,_main)=setup("ollama");let invalid=stream("Hello",true)+&stream("Unexpected",false);let(server,worker)=fixture(vec![("application/json",local_metadata().to_string()),("text/event-stream",invalid)]);assert!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),2);assert_eq!(ledger(&f,&g)["attempts"][0]["phase"],"uncertain");}

#[test]fn cancellation_during_actual_http_stream_keeps_the_owned_slot_until_the_future_drains(){
 let(f,_a,g,_p,o,main)=setup("ollama");let call=o.prepare_model("cancel-in-flight",&g,100,crate::assistant_memory::now()).unwrap();
 let listener=TcpListener::bind("127.0.0.1:0").unwrap();let port=listener.local_addr().unwrap().port();let received=Arc::new(AtomicBool::new(false));let observed=received.clone();
 let worker=thread::spawn(move||{
  listener.set_nonblocking(true).unwrap();let deadline=Instant::now()+Duration::from_secs(3);
  let mut socket=loop{match listener.accept(){Ok((s,_))=>break s,Err(e)if e.kind()==std::io::ErrorKind::WouldBlock=>{assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(2));},Err(e)=>panic!("accept: {e}")}};
  socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();let mut bytes=vec![];let mut chunk=[0u8;4096];let header;
  loop{let n=socket.read(&mut chunk).unwrap();assert!(n>0);bytes.extend_from_slice(&chunk[..n]);if let Some(end)=bytes.windows(4).position(|w|w==b"\r\n\r\n"){header=end+4;break;}}
  let length=String::from_utf8_lossy(&bytes[..header]).lines().find_map(|l|l.to_ascii_lowercase().strip_prefix("content-length:").map(|n|n.trim().parse::<usize>().unwrap())).unwrap();while bytes.len()-header<length{let n=socket.read(&mut chunk).unwrap();assert!(n>0);bytes.extend_from_slice(&chunk[..n]);}
  write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: 1000000\r\n\r\n{}",native_fixture_stream(&stream("Pending",false),"fixture-free")).unwrap();socket.flush().unwrap();observed.store(true,Ordering::Release);
  match socket.read(&mut chunk){Ok(0)=>{},Err(e)if matches!(e.kind(),std::io::ErrorKind::ConnectionReset|std::io::ErrorKind::BrokenPipe)=>{},other=>panic!("local HTTP client was not drained: {other:?}")}
 });
 let server=crate::local_chat::Server{id:"ollama",name:"Synthetic in-flight fixture",url:format!("http://127.0.0.1:{port}"),key:None};let ticket=crate::pet_capabilities::begin_local(&server.url,"fixture-free");crate::pet_capabilities::finish_local(ticket,Some(&local_metadata()));let channel=call.reservation.channel();let config=crate::pet_config::defaults();
 let result=run(async{
  let request=crate::local_chat::send_runtime_once(None,&channel,&server,"fixture-free",g.spec.intent.clone(),g.spec.intent.clone(),&call,&config);
  let interrupt=async{let until=Instant::now()+Duration::from_secs(3);while !received.load(Ordering::Acquire){assert!(Instant::now()<until);tokio::time::sleep(Duration::from_millis(2)).await;}assert_eq!(o.workers(),1);assert!(main.reserve_conversation("ollama",None).is_err());signal_stop(o.lease());assert!(o.drain(DrainOutcome::Confirmed).is_err());};
  let(result,_)=tokio::join!(request,interrupt);result
 });
 assert!(result.is_err());worker.join().unwrap();assert_eq!(o.workers(),1);call.finish(None).unwrap();assert_eq!(ledger(&f,&g)["attempts"][0]["phase"],"uncertain");drop(call);assert_eq!(o.workers(),0);assert!(o.drain(DrainOutcome::Uncertain).is_ok());assert!(main.reserve_conversation("ollama",None).is_err());
}

#[test]fn readiness_expiry_during_actual_http_does_not_interrupt_an_authorized_response(){
 let fresh=Arc::new(AtomicBool::new(true));let flag=fresh.clone();let(f,_a,g,_p,o,_main)=setup_with_fence("ollama",Arc::new(move|_,_,mode|if mode==Validation::FreshEffect&&!flag.load(Ordering::Acquire){Validity::Unknown}else{Validity::Current}));
 let age=fresh.clone();let(server,worker)=fixture_with_hook(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream("Long authorized response",true))],move|path|if path=="/v1/chat/completions"||path=="/api/chat"{age.store(false,Ordering::Release)});
 assert_eq!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).unwrap(),"Long authorized response");assert_eq!(worker.join().unwrap().len(),2);assert_eq!(ledger(&f,&g)["attempts"][0]["phase"],"settled");assert!(!o.current(crate::assistant_memory::now()));assert!(o.policy_current(crate::assistant_memory::now()));assert!(o.worker(crate::assistant_memory::now()).is_err());assert!(o.readiness_worker(crate::assistant_memory::now()).is_ok());
}
#[test]fn permission_change_during_actual_http_still_invalidates_the_response_and_next_call(){
 let allowed=Arc::new(AtomicBool::new(true));let flag=allowed.clone();let(f,_a,g,_p,o,_main)=setup_with_fence("ollama",Arc::new(move|_,_,_|if flag.load(Ordering::Acquire){Validity::Current}else{Validity::Changed}));
 let revoke=allowed.clone();let(server,worker)=fixture_with_hook(vec![("application/json",local_metadata().to_string()),("text/event-stream",stream("Must not commit",true))],move|path|if path=="/v1/chat/completions"||path=="/api/chat"{revoke.store(false,Ordering::Release)});
 assert!(run(o.respond_once(None,&g,&server,"first",&crate::pet_config::defaults())).is_err());assert_eq!(worker.join().unwrap().len(),2);assert_eq!(ledger(&f,&g)["attempts"][0]["phase"],"uncertain");assert!(!o.policy_current(crate::assistant_memory::now()));assert!(o.readiness_worker(crate::assistant_memory::now()).is_err());assert_eq!(o.workers(),0);
}

#[cfg(target_os="linux")]#[path="step_tests.rs"]mod step_tests;

#[path="dispatcher_tests.rs"]mod dispatcher_tests;

#[test]fn catalogue_contention_during_existing_io_waits_for_current_without_authorizing_another_worker(){
 let target=Arc::new(OnceLock::<(std::path::PathBuf,String,String)>::new());let captured=target.clone();let fence=Arc::new(move|_:&Lease,_:&Hold,_:Validation|{let Some((path,id,pet))=captured.get()else{return Validity::Current;};let store=Store::ensure(path).unwrap();match crate::pet_runtime::native_validity::read_goal(&store,id,pet){Ok(_)=>Validity::Current,Err(v)=>v}});
 let(f,_a,g,_p,o,_main)=setup_with_fence("ollama",fence);target.set((f.path.join("goals"),g.id.clone(),g.spec.owner.pet_id.clone())).unwrap();let worker=o.worker(crate::assistant_memory::now()).unwrap();let path=f.path.join("goals");let(tx,rx)=std::sync::mpsc::channel();let locker=thread::spawn(move||{let store=Store::ensure(&path).unwrap();let lock=store.test_lock(true).unwrap();tx.send(()).unwrap();thread::sleep(Duration::from_millis(80));drop(lock);});rx.recv().unwrap();
 assert!(!o.current(crate::assistant_memory::now()));assert!(o.worker(crate::assistant_memory::now()).is_err());assert!(worker.in_flight_current(crate::assistant_memory::now()));locker.join().unwrap();assert_eq!(o.workers(),1);assert!(ledger(&f,&g).is_null());assert_eq!(f.store().read(&g.id,"ai_ollama").unwrap().revision,g.revision);
}
#[test]fn in_flight_observation_retries_only_typed_busy_with_a_bound_and_stop_remains_immediate(){
 use std::sync::atomic::AtomicU8;
 let mode=Arc::new(AtomicU8::new(0));let captured=mode.clone();let(f,_a,g,_p,o,_main)=setup_with_fence("ollama",Arc::new(move|_,_,_|match captured.load(Ordering::Acquire){0=>Validity::Current,1=>Validity::Busy,_=>Validity::Unknown}));let worker=o.worker(crate::assistant_memory::now()).unwrap();
 mode.store(2,Ordering::Release);let at=Instant::now();assert!(!worker.in_flight_current(crate::assistant_memory::now()));assert!(at.elapsed()<Duration::from_millis(100));
 mode.store(1,Ordering::Release);let at=Instant::now();assert!(!worker.in_flight_current(crate::assistant_memory::now()));assert!(at.elapsed()>=Duration::from_millis(950)&&at.elapsed()<Duration::from_secs(2));assert!(o.live.hold.occupies_slot());
 let lease=o.lease().clone();let stop=thread::spawn(move||{thread::sleep(Duration::from_millis(20));signal_stop(&lease);});let at=Instant::now();assert!(!worker.in_flight_current(crate::assistant_memory::now()));assert!(at.elapsed()<Duration::from_millis(500));stop.join().unwrap();assert!(o.live.hold.occupies_slot());assert!(ledger(&f,&g).is_null());drop(worker);assert_eq!(o.workers(),0);
}


#[test]fn actual_runtime_body_can_be_reviewed_before_any_worker_budget_or_transport(){
 let(f,_a,g,_p,o,_main)=setup("ollama");let reservation=o.live.chat.reserve_for_goal(&o.live.lease.provider,&o.live.lease.conversation_id,&o.live.lease.goal_id,o.live.hold.clone()).unwrap();let channel=reservation.channel();let server=crate::local_chat::Server{id:"ollama",name:"No IO preview",url:"http://127.0.0.1:1".into(),key:None};let prepared=crate::local_chat::prepare_runtime_request(&channel,&server,&o.lease().model,g.spec.intent.clone(),"Exact native untrusted metadata input".into(),&o.lease().provider,None,&crate::pet_config::defaults()).unwrap();assert_eq!(o.workers(),0);assert!(ledger(&f,&g).is_null());assert_eq!(prepared.body()["model"],"fixture-free");assert_eq!(prepared.body()["messages"].as_array().unwrap().last().unwrap()["content"],"Exact native untrusted metadata input");assert_eq!(prepared.server().url,server.url);assert!(prepared.body().get("tools").is_none());drop(prepared);drop(reservation);assert!(o.current(crate::assistant_memory::now()));assert!(ledger(&f,&g).is_null());
}
#[test]fn prepared_actual_body_is_the_only_body_sent_and_hashed_at_runtime_reservation(){
 let(f,_a,g,_p,o,_main)=setup("ollama");let call=o.prepare_model("reviewed-exact-body",&g,4096,crate::assistant_memory::now()).unwrap();let channel=call.reservation.channel();let text="Actual bytes from a synthetic model";let(server,http)=fixture(vec![("text/event-stream",crate::pet_runtime::lease_controller::memory_test_stream(text,true))]);let prepared=crate::local_chat::prepare_runtime_request(&channel,&server,&o.lease().model,g.spec.intent.clone(),"Exact reviewed metadata".into(),call.provider(),call.memory_message().unwrap(),&crate::pet_config::defaults()).unwrap();let reviewed=prepared.body().clone();assert!(ledger(&f,&g).is_null());let result=run(crate::local_chat::send_runtime_prepared(None,&channel,prepared,&call)).unwrap();call.finish(Some(result.accepted_output_bytes)).unwrap();call.record_result(&result.reply.text,result.accepted_output_bytes).unwrap();let requests=http.join().unwrap();assert_eq!(requests.len(),1);assert_eq!(requests[0].1,reviewed);assert_eq!(ledger(&f,&g)["attempts"][0]["inputHash"],crate::pet_runtime::model::fingerprint(&(&o.lease().id,"fixture-free",&reviewed)).unwrap());assert_eq!(ledger(&f,&g)["attempts"].as_array().unwrap().len(),1);
}

#[test]fn production_request_handoff_prepares_without_worker_then_sends_exact_body_with_one_original_admission(){
 let(f,_a,g,_p,o,_main)=setup("ollama");let(server,http)=fixture(vec![("text/event-stream",stream("Prepared original body",true))]);
 let prepared=o.prepare_actual_call(&g,&server,"Exact model input before worker".into(),None,&crate::pet_config::defaults()).unwrap();
 let reviewed=prepared.request.body().clone();assert_eq!(o.workers(),0);assert!(ledger(&f,&g).is_null());
 assert!(o.prepare_actual_call(&g,&server,"Cannot replace the pending turn".into(),None,&crate::pet_config::defaults()).is_err());assert_eq!(o.workers(),0);
 let(call,prepared)=o.consume_actual_call(&g,"one-retained-prepared-request",prepared,crate::assistant_memory::now()).unwrap();assert_eq!(o.workers(),1);assert!(ledger(&f,&g).is_null());
 let channel=call.reservation.channel();let result=run(crate::local_chat::send_runtime_prepared(None,&channel,prepared,&call)).unwrap();call.finish(Some(result.accepted_output_bytes)).unwrap();call.record_result(&result.reply.text,result.accepted_output_bytes).unwrap();
 let requests=http.join().unwrap();assert_eq!(requests.len(),1);assert_eq!(requests[0].1,reviewed);assert_eq!(ledger(&f,&g)["attempts"][0]["inputHash"],crate::pet_runtime::model::fingerprint(&(&o.lease().id,"fixture-free",&reviewed)).unwrap());drop(call);assert_eq!(o.workers(),0);assert!(o.current(crate::assistant_memory::now()));
}
#[test]fn stop_after_production_preparation_creates_neither_writer_attempt_nor_transport(){
 let(f,_a,g,_p,o,_main)=setup("ollama");let server=crate::local_chat::Server{id:"ollama",name:"Unreachable; must never contact",url:"http://127.0.0.1:1".into(),key:None};
 let prepared=o.prepare_actual_call(&g,&server,"Prepared before Stop".into(),None,&crate::pet_config::defaults()).unwrap();assert_eq!(o.workers(),0);o.live.hold.cancel();
 assert!(o.consume_actual_call(&g,"stopped-prepared-request",prepared,crate::assistant_memory::now()).is_err());assert!(ledger(&f,&g).is_null());assert_eq!(o.workers(),0);
}

#[test]fn prepared_production_body_cannot_be_rebound_to_another_goal_or_revision_before_writer(){
 let(f,_a,g,_p,o,_main)=setup("ollama");let server=crate::local_chat::Server{id:"ollama",name:"No IO in wrong-goal fixture",url:"http://127.0.0.1:1".into(),key:None};
 let mut changed=g.clone();changed.spec.intent="A different goal after a window switch".into();assert!(o.prepare_actual_call(&changed,&server,"Wrong goal".into(),None,&crate::pet_config::defaults()).is_err());assert!(ledger(&f,&g).is_null());
 let prepared=o.prepare_actual_call(&g,&server,"Original exact goal body".into(),None,&crate::pet_config::defaults()).unwrap();let mut revised=g.clone();revised.revision=nonce().unwrap();assert!(o.consume_actual_call(&revised,"must-not-rebind-prepared-body",prepared,crate::assistant_memory::now()).is_err());assert_eq!(o.workers(),0);assert!(ledger(&f,&g).is_null());assert!(o.current(crate::assistant_memory::now()));
}

#[cfg(target_os="linux")]#[path="system_sound_step_tests.rs"]mod system_sound_step_tests;
#[cfg(target_os="linux")]#[path="native_system_sound_task_tests.rs"]pub(in crate::pet_runtime)mod native_system_sound_task_tests;

fn native_fixture_stream(sse:&str,model:&str)->String{
 let mut out=String::new();let mut finished=false;
 for line in sse.lines(){let Some(raw)=line.strip_prefix("data:")else{continue;};let raw=raw.trim();if raw=="[DONE]"{if !finished{out.push_str(&format!("{}\n",json!({"model":model,"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":3,"eval_count":5})));finished=true;}continue;}let Ok(value)=serde_json::from_str::<Value>(raw)else{continue;};let content=value.pointer("/choices/0/delta/content").and_then(Value::as_str).unwrap_or("");let done=value.pointer("/choices/0/finish_reason").and_then(Value::as_str);let mut native=json!({"model":model,"message":{"role":"assistant","content":content},"done":done.is_some()});if let Some(reason)=done{native["done_reason"]=json!(reason);native["prompt_eval_count"]=json!(3);native["eval_count"]=json!(5);finished=true;}out.push_str(&format!("{native}\n"));
 }out
}

/// Synthetic signed accounting/result through the real original owner, without
/// provider IO. Used to verify selected-project result provenance and unknowns.
pub(in crate::pet_runtime)fn fixture_record_project_result(owner:&Owned,goal:&Record,server:&crate::local_chat::Server,request:&str,text:Option<&str>){
 let ticket=crate::pet_capabilities::begin_local(&server.url,"fixture-free");crate::pet_capabilities::finish_local(ticket,Some(&local_metadata()));
 let query=crate::pet_runtime::plans::reviewed_input(goal).unwrap();let config=crate::pet_config::defaults();
 let prepared=owner.prepare_actual_call(goal,server,query,None,&config).unwrap();
 let(call,prepared)=owner.consume_actual_call(goal,request,prepared,crate::assistant_memory::now()).unwrap();
 call.before_send_to(server,"fixture-free",prepared.body()).unwrap();
 call.finish(text.map(|s|s.len()as u64)).unwrap();if let Some(text)=text{call.record_result(text,text.len()as u64).unwrap();}
}
