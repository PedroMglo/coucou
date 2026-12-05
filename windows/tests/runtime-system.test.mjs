import test from 'node:test';import assert from 'node:assert/strict';
import {Bridge} from '../src/core/bridge.ts';import {RuntimeGoalActions,nativeAdmission} from '../src/core/runtime-goals.ts';import {systemRpmGoalPlan,systemRpmFromGoal,systemSoundGoalPlan,systemSoundFromGoal,systemSoundTaskAvailable,validateSystemReview} from '../src/core/runtime-system.ts';import {buildRuntimeSystemSound,systemAdmissionReview} from '../src/views/runtime-system-sound.ts';import {installFakeDom} from './fakedom.mjs';import {systemGoal,systemReview,outputKey} from './runtime-system-fixture.mjs';
installFakeDom();const flush=async()=>{for(let i=0;i<20;i++)await Promise.resolve();};
const budget=()=>({deadlineAt:Date.now()+60_000,maxModelCalls:0,maxToolCalls:2,maxOutputBytes:32768,maxTokens:null,maxCostMicros:null,payment:'runtimeOnly'});
test('System final criteria follow the last state without granting another output or protocol',()=>{
 const p=systemSoundGoalPlan(outputKey,[{kind:'volume',percent:35},{kind:'volume',percent:70},{kind:'mute',muted:true}]);assert.equal(p.steps.length,3);assert.deepEqual(p.verification.map(v=>v.predicate),[{kind:'systemSoundVolume',percent:70},{kind:'systemSoundMute',muted:true}]);const g=systemGoal();assert.equal(systemSoundFromGoal(g).verification.length,2);g.plans[0].steps[1].operation.arguments.targetKey='audio-ffffffffffffffff';assert.equal(systemSoundFromGoal(g),null);for(const bad of [-1,101,2.5,NaN])assert.throws(()=>systemSoundGoalPlan(outputKey,[{kind:'volume',percent:bad}]));assert.throws(()=>systemSoundGoalPlan('default',[{kind:'mute',muted:true}]));assert.equal(systemSoundTaskAvailable(systemGoal(),{lifecycle:'active',capabilities:[{id:'system.sound.volume',support:'supported',availability:'ready',callers:['nativeUser']},{id:'system.sound.mute',support:'supported',availability:'ready',callers:['nativeUser']}]}),false);
});
test('System controller captures owner/context/criteria before waiting and confirmation reuses original native token',async()=>{
 const g=systemGoal(),original=structuredClone(g),limits=budget(),sent=[];let release;const ready=new Promise(r=>release=r);const transport={petRuntimePrepareSystem:async input=>{sent.push(['prepare',structuredClone(input)]);await ready;return systemReview(original,input);},petRuntimeRefreshReadiness:async()=>{throw Error('System must not prepare inference');},petRuntimeConfirmAdmission:async input=>{sent.push(['confirm',structuredClone(input)]);return {status:'blocked',reason:'busy',retryable:true};}};const a=new RuntimeGoalActions(()=>{},transport);const pending=a.prepareSystem(g,limits,'system-native-request');g.spec.owner.petId='agent_codex';g.spec.intent='Changed while waiting';limits.maxModelCalls=50;release();await pending;assert.equal(sent[0][1].petId,'ai_ollama');assert.equal(sent[0][1].budget.maxModelCalls,0);assert.equal(a.reviews.get(original.id).ticket.proposal.intent,original.spec.intent);await a.confirmAdmission(g,true);g.revision='another-window-revision';await a.confirmAdmission(g,true);assert.deepEqual(sent[1],sent[2]);assert.deepEqual(sent[1][1],{petId:'ai_ollama',goalId:original.id,revision:original.revision,token:'native-system-token',approve:true});assert.equal(sent.length,3);assert.equal(nativeAdmission({...original,admissions:[{spec:{schemaVersion:27}}]}),true);
});
test('Unexpected model, target, criterion or step changes never become a confirmable System review',async()=>{
 const g=systemGoal(),limits=budget(),input={requestId:'native',budget:limits};for(const mutate of [r=>r.ticket.proposal.resolvedModel='remote-model',r=>r.ticket.proposal.nativeSystemPlan.output.petId='agent_codex',r=>r.ticket.proposal.nativeSystemPlan.steps[0].operation.arguments.percent=90,r=>r.ticket.proposal.nativeVerification.conditions[0].predicate.percent=90]){const r=systemReview(g,input);mutate(r);let confirms=0;const a=new RuntimeGoalActions(()=>{},{petRuntimePrepareSystem:async()=>r,petRuntimeConfirmAdmission:async()=>{confirms++;}});await assert.rejects(a.prepareSystem(g,limits,'native'));assert.equal(a.reviews.size,0);assert.equal(confirms,0);}const r=systemReview(g,input);assert.doesNotThrow(()=>validateSystemReview(r,g,limits,systemSoundFromGoal(g).verification,'native'));
});
test('Native output discovery is explicit, pet-scoped and ignores responses after owner or view changes',async()=>{
 const saved=Bridge.petSoundSnapshot;let pet='ai_ollama',active=true,resolve;const sent=[];Bridge.petSoundSnapshot=async id=>{sent.push(id);return new Promise(r=>resolve=r);};const view=buildRuntimeSystemSound({pet:()=>pet,active:()=>active,changed(){}});const read=view.el.find('button').find(b=>b.textContent==='Consultar saídas autorizadas');
 try{assert.equal(sent.length,0);read.fire('click');pet='integration_spotify';view.invalidate();resolve({available:true,outputs:[{key:outputKey,kind:'output',controllable:true,label:'Original output'}]});await flush();assert.throws(()=>view.capture());read.fire('click');resolve({available:true,outputs:[{key:outputKey,kind:'output',controllable:true,label:'Own output'}]});await flush();assert.deepEqual(sent,['ai_ollama','integration_spotify']);assert.equal(view.capture().steps[0].operation.arguments.targetKey,outputKey);active=false;assert.throws(()=>view.capture());}
 finally{view.dispose();Bridge.petSoundSnapshot=saved;}
});

test('Task sound controls require explicit task caller projection while an unresolved permitted target can be actively resolved',()=>{
 const g=systemGoal(),d={lifecycle:'active',capabilities:['system.sound.volume','system.sound.mute'].map(id=>({id,support:'supported',availability:'unknown',reason:'targetRequired',callers:['nativeUser','taskRuntime']}))};assert.equal(systemSoundTaskAvailable(g,d),true);d.capabilities[1].availability='unavailable';d.capabilities[1].reason='permissionDenied';assert.equal(systemSoundTaskAvailable(g,d),false);d.capabilities[1].availability='unknown';d.capabilities[1].callers=['providerModel'];assert.equal(systemSoundTaskAvailable(g,d),false);d.capabilities[1].callers=['taskRuntime'];d.lifecycle='inactive';assert.equal(systemSoundTaskAvailable(g,d),false);
});


test('Requested System start is captured once in the exact review and never resolves inference',async()=>{
 const g=systemGoal(),original=structuredClone(g),limits=budget(),sent=[];let release;
 const a=new RuntimeGoalActions(()=>{},{petRuntimePrepareSystem:async input=>{sent.push(structuredClone(input));await new Promise(r=>release=r);const r=systemReview(original,input);r.ticket.proposal.executionStart={schemaVersion:1,mode:'whenAvailable',scope:'nativeSystemPlan'};return r;},petRuntimeRefreshReadiness:async()=>{throw Error('No inference for a System plan');}});
 const pending=a.prepareSystem(g,limits,'system-requested',undefined,true);g.spec.owner.petId='agent_codex';limits.maxToolCalls=99;release();await pending;
 assert.equal(sent.length,1);assert.equal(sent[0].petId,original.spec.owner.petId);assert.equal(sent[0].budget.maxToolCalls,2);assert.equal(sent[0].start,'whenAvailable');assert.equal(a.reviews.get(original.id).ticket.proposal.executionStart.scope,'nativeSystemPlan');
});
test('Unrequested, missing or widened System start never becomes confirmable',async()=>{
 for(const [wanted,start]of [[false,{schemaVersion:1,mode:'whenAvailable',scope:'nativeSystemPlan'}],[true,undefined],[true,{schemaVersion:1,mode:'whenAvailable',scope:'finiteResponse'}],[true,{schemaVersion:1,mode:'whenAvailable',scope:'nativeSystemPlan',newGrant:true}]]){
  const g=systemGoal(),limits=budget(),r=systemReview(g,{requestId:'invalid-start',budget:limits});if(start)r.ticket.proposal.executionStart=start;
  const a=new RuntimeGoalActions(()=>{},{petRuntimePrepareSystem:async()=>r});await assert.rejects(a.prepareSystem(g,limits,'invalid-start',undefined,wanted),/arranque de Sistema/);assert.equal(a.reviews.size,0);
 }
});


test('RPM draft and native review bind one exact name, scope and criterion',()=>{
 const name='libstdc++',g=systemGoal(),plan=systemRpmGoalPlan(name),limits={...budget(),maxToolCalls:1};
 g.spec.criteria=plan.criteria;
 g.plans[0].steps=[{...g.plans[0].steps[0],...plan.steps[0]}];
 for(const invalid of ['','--all','/tmp/package','rpm*','two names','x'.repeat(97)])assert.throws(()=>systemRpmGoalPlan(invalid));
 assert.deepEqual(systemRpmFromGoal(g),plan);
 const requestId='rpm-exact-review',r=systemReview(g,{requestId,budget:limits}),p=r.ticket.proposal,n=p.nativeSystemPlan;
 delete n.output;
 n.schemaVersion=3;
 n.inventory={schemaVersion:1,kind:'systemRpmInventory',rpmPackage:name,petId:g.spec.owner.petId,grantRevision:'d'.repeat(32),
  host:{bootId:'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee',pidNamespace:1,mountNamespace:2}};
 p.nativeVerification.schemaVersion=7;
 p.nativeVerification.criteriaCount=1;
 p.nativeVerification.conditions=[{...p.nativeVerification.conditions[0],predicate:plan.verification[0].predicate}];
 assert.doesNotThrow(()=>validateSystemReview(r,g,limits,plan.verification,requestId));
 assert.ok(systemAdmissionReview(n).textContent.includes(name));
 for(const mutate of [
  v=>v.nativeSystemPlan.inventory.rpmPackage='other',
  v=>v.nativeSystemPlan.inventory.kind='systemHostInventory',
  v=>v.nativeSystemPlan.steps[0].operation.arguments.name='other',
  v=>v.nativeSystemPlan.steps[0].operation.arguments.path='/tmp/package',
  v=>v.nativeVerification.conditions[0].predicate={kind:'systemHostInventoryObserved'},
  v=>v.nativeVerification.conditions[0].predicate.name='other',
  v=>v.budget.maxModelCalls=1,
 ]){
  const changed=structuredClone(r);
  mutate(changed.ticket.proposal);
  assert.throws(()=>validateSystemReview(changed,g,limits,plan.verification,requestId));
 }
 g.plans[0].steps[0].operation.arguments.path='/tmp/package';
 assert.equal(systemRpmFromGoal(g),null);
});
