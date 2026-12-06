import {beforeEach, test} from 'node:test';
import assert from 'node:assert/strict';
import {installFakeDom} from './fakedom.mjs';
import {State, DEFAULT_SETTINGS} from '../src/core/state.ts';
import {buildApproval} from '../src/views/views.ts';

installFakeDom();
beforeEach(() => {
  State.settings = {...DEFAULT_SETTINGS};
  State.tasks = [];
  State.mode = 'expanded';
  State.view = 'approval';
});
function fixture(t, pet) {
  let now = 0;
  t.mock.method(performance, 'now', () => now);
  t.mock.timers.enable({apis: ['setTimeout']});
  const request = {requestId: `hook-${pet}`, sessionId: 'native-session', pillId: pet, tool: 'Bash', command: 'pwd'};
  State.pendingApproval = request;
  State.focusId = pet;
  const answers = [], handoffs = [];
  const view = buildApproval({
    decide: (...args) => answers.push(args),
    answerInTerminal: context => handoffs.push(context),
    foldApproval() {},
  });
  assert.ok(view.el.querySelector('.approval-stack'));
  assert.ok(view.el.querySelector('.approval-feedback'));
  view.el.isConnected = true;
  view.el.classList.add('on');
  view.sync();
  request.presentationReady = true;
  view.sync();
  const ready = () => { now = 601; view.sync(); };
  return {view, request, ready, answers, handoffs};
}

for (const pet of ['agent_codex', 'agent_copilot', 'agent_antigravity']) {
  test(`${pet} hook card discloses once-only scope and offers a non-authorizing terminal handoff`, t => {
    const f = fixture(t, pet);
    assert.match(f.view.el.textContent, /hook.*só.*chamada/i);
    assert.match(f.view.el.textContent, /sessão.*memoriza/);
    assert.ok(f.view.el.find('button').some(b => /Allow once|Permitir uma vez/.test(b.textContent)));
    const terminal = f.view.el.find('button').find(b => /Reply in terminal|Responder no terminal/.test(b.textContent));
    assert.ok(terminal);
    terminal.fire('click');
    assert.deepEqual(f.handoffs, []);
    f.ready();
    terminal.fire('click');
    assert.deepEqual(f.handoffs, [{requestId: `hook-${pet}`, sessionId: 'native-session', petId: pet, view: 'approval'}]);
    assert.deepEqual(f.answers, []);
  });
}

test('a replaced or non-visible hook card cannot hand off another request or answer it', t => {
  const f = fixture(t, 'agent_copilot');
  f.ready();
  const old = f.view.el.find('button').find(b => /Reply in terminal|Responder no terminal/.test(b.textContent));
  assert.ok(old);
  State.pendingApproval = {...f.request, requestId: 'new-request'};
  old.fire('click');
  f.view.sync();
  f.view.el.isConnected = false;
  for (const button of f.view.el.find('button')) button.fire('click');
  assert.deepEqual(f.handoffs, []);
  assert.deepEqual(f.answers, []);
});
