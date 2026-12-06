import {test} from 'node:test';import assert from 'node:assert/strict';
import {approvalContext,sameApproval,canAnswerApproval,presentApproval} from '../src/core/approval-presentation.ts';
import {Tracked} from '../src/core/anim.ts';
import {State} from '../src/core/state.ts';
import {Island} from '../src/island/island.ts';
import {internals} from './tauri.mjs';
import {Bridge} from '../src/core/bridge.ts';
const candidate=(id='A')=>({requestId:id,sessionId:'session-'+id,pillId:'agent_codex',presentationReady:false});
const deferred=()=>{let resolve;return {promise:new Promise(r=>resolve=r),finish:v=>resolve(v)};};
const flush=()=>new Promise(r=>setTimeout(r,0));
function fixture(){let current=candidate(),visible=true;const calls=[];const context=approvalContext(current,'approval');return {context,calls,setCurrent:value=>current=value,setVisible:value=>visible=value,host:{current:c=>sameApproval(c,current),visible:()=>visible,prepare:async()=>true,acknowledge:async c=>{calls.push(['ack',c.requestId]);return true;},ready:c=>calls.push(['ready',c.requestId]),handoff:c=>calls.push(['handoff',c.requestId])}};}
test('ACK waits for completed presentation and native confirmation before enabling a decision',async()=>{
 const f=fixture(),paint=deferred(),native=deferred();f.host.prepare=()=>paint.promise;f.host.acknowledge=c=>{f.calls.push(['ack',c.requestId]);return native.promise;};
 const pending=presentApproval(f.context,f.host);await flush();assert.deepEqual(f.calls,[]);paint.finish(true);await flush();assert.deepEqual(f.calls,[['ack','A']]);native.finish(true);assert.equal(await pending,true);assert.deepEqual(f.calls,[['ack','A'],['ready','A']]);
});
for(const failure of ['not-visible','prepare-false','native-false','throws'])test(`${failure} never claims presentation or answers anything`,async()=>{
 const f=fixture();if(failure==='not-visible')f.setVisible(false);if(failure==='prepare-false')f.host.prepare=async()=>false;if(failure==='native-false')f.host.acknowledge=async()=>false;if(failure==='throws')f.host.prepare=async()=>{throw Error('unavailable');};
 assert.equal(await presentApproval(f.context,f.host),false);assert.deepEqual(f.calls,[['handoff','A']]);
});
test('a newer B during preparation prevents ACK for A and never hands off B',async()=>{
 const f=fixture(),paint=deferred();f.host.prepare=()=>paint.promise;const pending=presentApproval(f.context,f.host);f.setCurrent(candidate('B'));paint.finish(true);
 assert.equal(await pending,false);assert.deepEqual(f.calls,[['handoff','A']]);
});
test('a late native A receipt cannot enable or close B',async()=>{
 const f=fixture(),native=deferred();f.host.acknowledge=c=>{f.calls.push(['ack',c.requestId]);return native.promise;};const pending=presentApproval(f.context,f.host);await flush();f.setCurrent(candidate('B'));native.finish(true);
 assert.equal(await pending,false);assert.deepEqual(f.calls,[['ack','A'],['handoff','A']]);
});
test('an answer needs its captured request, visible surface and confirmed presentation',()=>{
 const a=candidate(),context=approvalContext(a,'approval');assert.equal(canAnswerApproval(context,a,true),false);a.presentationReady=true;
 assert.equal(canAnswerApproval(context,a,true),true);assert.equal(canAnswerApproval(context,a,false),false);assert.equal(canAnswerApproval(context,{...candidate('B'),presentationReady:true},true),false);
 assert.equal(canAnswerApproval(context,{...a,sessionId:'other'},true),false);assert.equal(canAnswerApproval(context,{...a,pillId:'agent_copilot'},true),false);
});
test('captured IDs are immutable and never rebind when the source object changes',()=>{
 const a=candidate(),context=approvalContext(a,'question');a.requestId='B';assert.equal(context.requestId,'A');assert.equal(Object.isFrozen(context),true);assert.equal(sameApproval(context,a),false);
});

test('a failed terminal handoff keeps the exact card retryable without sending a permission',async t=>{
 const previous=State.pendingApproval,request={...candidate(),pillId:'agent_copilot'};
 State.pendingApproval=request;t.after(()=>{State.pendingApproval=previous;});
 let reject;const calls=[];
 t.mock.method(Bridge,'approvalHandoff',id=>{calls.push(id);return new Promise((_,no)=>reject=no);});
 const card=Object.create(Island.prototype),context=approvalContext(request,'approval');
 const pending=card.handoffApproval(context);
 assert.equal(request.answering,true);
 await card.handoffApproval(context);assert.deepEqual(calls,['A']);
 reject(Error('relay unavailable'));await pending;
 assert.equal(State.pendingApproval,request);assert.equal(request.answering,false);
 assert.match(request.feedback,/relay unavailable/);
});
test('a late failed handoff never changes the replacement card',async t=>{
 const previous=State.pendingApproval,request=candidate();State.pendingApproval=request;
 t.after(()=>{State.pendingApproval=previous;});let reject;
 t.mock.method(Bridge,'approvalHandoff',()=>new Promise((_,no)=>reject=no));
 const card=Object.create(Island.prototype),pending=card.handoffApproval(approvalContext(request,'approval'));
 const replacement=candidate('B');State.pendingApproval=replacement;reject(Error('old handoff failed'));await pending;
 assert.equal(State.pendingApproval,replacement);assert.equal(replacement.feedback,undefined);assert.equal(replacement.answering,undefined);
});

test('the first decision lays out and prepares the complete surface with animation frames stalled', async (test) => {
  const approval = candidate();
  const context = approvalContext(approval, 'approval');
  const previousState = {mode: State.mode, view: State.view, pendingApproval: State.pendingApproval, focusId: State.focusId};
  const environment = {
    document: {hidden: false}, innerWidth: 720, innerHeight: 560,
    getComputedStyle: node => ({display: 'block', visibility: 'visible', opacity: node.opacity ?? '1'}),
    requestAnimationFrame: () => 1,
  };
  const previousEnvironment = Object.fromEntries(Object.keys(environment).map(key => [key, globalThis[key]]));
  Object.assign(globalThis, environment);
  Object.assign(State, {mode: 'hidden', view: 'overview', pendingApproval: approval, focusId: approval.pillId});
  test.after(() => {
    Object.assign(globalThis, previousEnvironment);
    Object.assign(State, previousState);
  });

  const card = Object.create(Island.prototype);
  card.approvalEpoch = 0;
  card.frames = {wake() {}};
  card.width = new Tracked(184);
  card.height = new Tracked(0);
  card.radius = new Tracked(0);
  card.contentEl = {opacity: '0'};
  const control = {getBoundingClientRect: () => ({left: 167, right: 250, top: 100, bottom: 130, width: 83, height: 30})};
  const view = {
    isConnected: true, classList: {contains: value => value === 'on'},
    querySelectorAll: () => [control], querySelector: () => control,
  };
  card.views = new Map([['approval', {el: view}]]);
  card.targetSize = () => ({w: 640, h: 184, r: 20});
  card.islandEl = {getBoundingClientRect: () => {
    const {x, w, h} = card.islandRect();
    return {left: x, right: x + w, top: 0, bottom: h};
  }};
  card.applyGeometry = () => {};
  card.renderAlert = view => Object.assign(State, {mode: 'expanded', view});
  const handoffs = [];
  card.handoffApproval = scope => { handoffs.push(scope.requestId); };
  card.syncDom = () => {
    assert.equal(card.width.value, 640);
    assert.equal(card.height.value, 184);
    // A fully sized DOM under the hidden content shell is still ineligible.
    assert.equal(card.approvalVisible(context), false);
    card.contentEl.opacity = '1';
  };

  const wire = [];
  test.mock.method(internals, 'invoke', async (command, args) => {
    wire.push([command, args]);
    return true;
  });
  assert.equal(await card.presentApproval(context), true);
  assert.equal(approval.presentationReady, true);
  assert.deepEqual(handoffs, []);
  assert.deepEqual(wire, [
    ['set_island_rect', {x: 40, y: 0, width: 640, height: 184}],
    ['set_collapsed', {collapsed: false}],
    ['approval_presented', {requestId: 'A', sessionId: 'session-A', petId: 'agent_codex'}],
  ]);
});
