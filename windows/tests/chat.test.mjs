// The chat view (src/views/chat.ts) on a fake DOM, through the real bridge:
// the model switcher asks for a provider's models only once it is picked and
// has a key, picking saves the settings, and a streamed answer grows in place.

import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { installFakeDom } from "./fakedom.mjs";
import { calls, emit, internals, sent } from "./tauri.mjs";

installFakeDom();
const { buildPrompt } = await import("../src/views/chat.ts");
const { DEFAULT_SETTINGS, State } = await import("../src/core/state.ts");
const {rememberDialogue}=await import("../src/core/chat-dialogue.ts");
const {PROVIDERS}=await import("../src/core/providers.ts");
const {PetFactory}=await import("../src/core/pet-factory.ts");
const {SessionChat}=await import('../src/core/session-chat.ts');
const {Bridge}=await import('../src/core/bridge.ts');

/** What the mocked Rust side answers, by command. */
let answers;
const plainInvoke = internals.invoke;
internals.invoke = async (cmd, args) => {
  const result = await plainInvoke(cmd, args);
  if (cmd in answers) return typeof answers[cmd] === "function" ? answers[cmd](args) : answers[cmd];
  return result;
};

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

let view;
beforeEach(() => {
  calls.length = 0;
  const providers=[...PROVIDERS.map(p=>p.id),...PetFactory.services];
  for(const provider of providers)rememberDialogue(provider,{id:`ui-fixture-${provider}`,messages:[]});
  answers = {chat_conversation:({provider})=>({id:`ui-fixture-${provider}`,messages:[]}),cli_agent_pending:[]};
  State.settings = { ...DEFAULT_SETTINGS, chatModels: {} };
  State.chatHistory = [];
  State.stateOverride = null;
  State.chatBusyProviders.clear();
  State.chatFeedback.clear();
  State.preparedChat=null;
  State.view = "prompt";
  State.droppedFile = null;
  view = buildPrompt(() => {});
  view.sync();
});

const $ = (cls) => view.el.querySelector(cls);
const chips = () => view.el.find(".picker-chip").map((c) => c.textContent);
const models = () => view.el.find(".picker-model").map((m) => m.textContent);

const attachmentTurn = (id, index, phase, messagesAdded, conversationId='attachments-cid') => ({
  id, provider:'ollama', petId:'ai_ollama', conversationId, messageIndex:index, messagesAdded, phase,
  started:1, updated:2,
  attachments:[
    {id:'original-a',name:'<igual>.txt',kind:'file',size:3,entries:1,sequence:1},
    {id:'original-b',name:'<igual>.txt',kind:'file',size:4,entries:1,sequence:2},
  ],
});
const attachmentMessages = [
  {role:'user',content:'Read the two copies'},
  {role:'assistant',content:'Synthetic reply'},
  {role:'user',content:'A later unrelated question'},
  {role:'assistant',content:'Unrelated reply'},
];

test('inline chat shows the exact historical copies next to their request and hides them when the CID changes',async()=>{
  State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.focusId='ai_ollama';State.mode='expanded';
  const first = {...attachmentTurn('first',0,'done',2), preparation:[
    {id:'original-b',coverage:'partial'},{id:'original-a',coverage:'full'},
  ]};
  let snapshot={id:'attachments-cid',messages:attachmentMessages,busy:false,
    attachmentHistory:[first,attachmentTurn('foreign',2,'done',2,'different-cid')]};
  answers.chat_conversation=()=>snapshot;
  view=buildPrompt(()=>{});view.sync();await flush();view.sync();
  const log=$('.chat-log'),card=log.children[0];
  assert.equal(card.tagName,'DETAILS');
  assert.equal(card.find('summary')[0].textContent,'Anexos deste pedido (2)');
  assert.equal(log.children[1].textContent,'Read the two copies');
  assert.deepEqual(card.find('code').map(code=>code.textContent),['original-a','original-b']);
  assert.deepEqual(card.find('li').map(row=>row.find('span').at(-1).textContent),
    ['Texto preparado na íntegra','Texto preparado parcialmente']);
  assert.match(card.textContent,/Leitura pelo modelo por confirmar/);
  assert.equal(card.find('button').length,0);
  assert.equal(card.find('img').length,0);
  assert.equal(log.find('.chat-attachment-history').length,1);
  snapshot={id:'different-cid',messages:attachmentMessages,busy:false,attachmentHistory:[]};
  await emit('assistant-history-changed','ollama');await flush();view.sync();
  assert.equal(log.find('.chat-attachment-history').length,0);
  assert.deepEqual(sent('pet_document_renew'),[]);
});

test('floating chat keeps interrupted attachment evidence distinct from later messages and does not show it in terminal sessions',async()=>{
  State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};
  const records=[attachmentTurn('first',0,'done',2),attachmentTurn('interrupted',2,'interrupted',0),attachmentTurn('invalid-pair',1,'done',2)];
  const target={petId:'ai_ollama',provider:'ollama',origin:'mochi',sessionId:'attachments-cid',conversationId:'attachments-cid'};
  const session=new SessionChat({
    history:async t=>({target:t,messages:attachmentMessages.map((m,i)=>({...m,id:String(i)})),attachmentHistory:structuredClone(records),busy:false,capabilities:{history:true,send:true,cancel:true}}),
    send:async()=>assert.fail('Opening history must not send'),cancel:async()=>false,
  },()=>floating?.sync());
  const floating=buildPrompt(()=>{},session);
  await session.select(target);
  const log=floating.el.querySelector('.chat-log'),cards=log.find('.chat-attachment-history');
  assert.equal(cards.length,2);
  assert.deepEqual(cards[0].find('li').map(row=>row.find('span').at(-1).textContent),
    ['Cobertura da preparação por confirmar','Cobertura da preparação por confirmar']);
  assert.equal(log.children[3],cards[1]);
  assert.equal(log.children[4].textContent,'A later unrelated question');
  assert.match(cards[1].textContent,/pedido sem mensagens guardadas.*Pedido interrompido/);
  assert.doesNotMatch(cards[1].textContent,/Texto preparado/);
  assert.doesNotMatch(cards[1].textContent,/Cobertura da preparação por confirmar/);
  cards[0].open=true;
  await session.refresh();
  assert.equal(log.find('.chat-attachment-history')[0],cards[0]);
  assert.equal(cards[0].open,true);
  await session.select({...target,origin:'external'});
  assert.equal(log.find('.chat-attachment-history').length,0);
  assert.deepEqual(sent('pet_document_renew'),[]);
});

test('an interrupted inline conversation displays its canonical original request without inventing messages',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.focusId='ai_ollama';State.mode='expanded';State.chatHistory=[];
 const taskNotice={taskId:'stopped-task',provider:'ollama',conversationId:'stopped-cid',phase:'stopped',query:'Pedido original interrompido',message:'Interrompido; verifica os efeitos.'};
 answers.chat_conversation=()=>({id:'stopped-cid',messages:[],busy:false,notice:taskNotice.message,taskNotice});
 view=buildPrompt(()=>{});view.sync();await flush();view.sync();
 assert.equal($('.task-notice').hidden,false);assert.match($('.task-notice').textContent,/Pedido original interrompido/);assert.deepEqual(State.chatHistory,[]);
 assert.deepEqual(sent('chat_send'),[]);assert.deepEqual(sent('assistant_resume_task'),[]);
});

test('new success clears the old native Stop status while another pet never borrows its request',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.focusId='ai_ollama';State.mode='expanded';State.chatHistory=[];
 const warning='Interrompido; verifica os efeitos.';let snapshot={id:'stopped-cid',messages:[],busy:false,notice:warning,taskNotice:{taskId:'stopped-task',provider:'ollama',conversationId:'stopped-cid',phase:'stopped',query:'Original de Ollama',message:warning}};
 answers.chat_conversation=()=>snapshot;view=buildPrompt(()=>{});view.sync();await flush();view.sync();assert.equal($('.task-notice').hidden,false);
 snapshot={id:'stopped-cid',messages:[{role:'user',content:'Novo pedido'},{role:'assistant',content:'Resposta nova'}],busy:false};emit('assistant-history-changed','ollama');await flush();view.sync();
 assert.equal($('.task-notice').hidden,true);assert.notEqual(State.chatFeedback.get('ollama'),warning);
 State.settings={...State.settings,chatProvider:'codex'};State.focusId='agent_codex';view.sync();assert.equal($('.task-notice').hidden,true);
});

test("the model button shows the active provider's model", () => {
  assert.equal($(".model-name").textContent, "claude-opus-5");
  State.settings = { ...State.settings, chatProvider: "google" };
  view.sync();
  assert.equal($(".model-name").textContent, "gemini-2.0-flash");
  State.settings = { ...State.settings, chatProvider: "ollama" };
  view.sync();
  assert.equal($(".model-name").textContent, "Perfil definido para o pet");
});

test("a provider without a key is never asked for its models", async () => {
  answers.secret_present = false;
  $(".model-btn").fire("click");
  await flush();
  assert.ok($(".chat-body").classList.contains("picking"));
  assert.deepEqual(chips(), ["Anthropic", "Google", "OpenAI", "OpenRouter", "Codex", "Antigravity", "Copilot"]);
  assert.deepEqual(sent("secret_present"), [{ key: "anthropic-api-key" }]);
  assert.deepEqual(sent("chat_models"), []);
  assert.match($(".picker-status").textContent, /No API key/);
});

test("with a key, the models are listed and picking one saves it", async () => {
  answers.secret_present = true;
  answers.chat_models = [
    { id: "claude-opus-5", label: "Claude Opus 5" },
    { id: "claude-sonnet-5", label: "Claude Sonnet 5" },
  ];
  $(".model-btn").fire("click");
  await flush();
  assert.deepEqual(sent("chat_models"), [{ provider: "anthropic" }]);
  assert.deepEqual(models(), ["Claude Opus 5", "Claude Sonnet 5"]);
  view.el.find(".picker-model")[1].fire("click");
  assert.equal(State.settings.model, "claude-sonnet-5");
  assert.equal(sent("save_settings").at(-1).settings.model, "claude-sonnet-5");
  assert.ok(!$(".chat-body").classList.contains("picking"));
  assert.equal($(".model-name").textContent, "claude-sonnet-5");
});

test("switching provider saves it and asks the new provider only", async () => {
  answers.secret_present = (args) => args.key === "google-api-key";
  answers.chat_models = (args) => (args.provider === "google" ? [{ id: "gemini-2.5-flash", label: "gemini-2.5-flash" }] : []);
  $(".model-btn").fire("click");
  await flush();
  assert.deepEqual(sent("chat_models"), []);
  view.el.find(".picker-chip")[1].fire("click");
  await flush();
  assert.equal(State.settings.chatProvider, "google");
  assert.deepEqual(sent("chat_models"), [{ provider: "google" }]);
  assert.equal(State.settings.chatModels.google, undefined);
  assert.equal(sent("save_settings").at(-1).settings.chatModels.google, undefined);
  assert.deepEqual(models(), ["gemini-2.5-flash"]);
  view.el.find(".picker-model")[0].fire("click");
  await flush();
  assert.equal(State.settings.chatModels.google, "gemini-2.5-flash");
});

test("a local answer streams into one reply, then the finished text replaces it", async () => {
  let finish;
  answers.chat_send = () => new Promise((resolve) => (finish = resolve));
  const input = $(".chat-input");
  input.value = "hello";
  $(".send-btn").fire("click");
  await flush();
  view.sync(); // what State.notify() does in the island
  assert.ok($(".model-btn").disabled, "no switching mid-answer");
  assert.ok($(".typing"), "dots until the first visible text");

  emit("chat-delta", ""); // still thinking
  assert.ok($(".typing"));
  emit("chat-delta", "Hel");
  emit("chat-delta", "Hello **there**");
  view.sync(); // another view update mid-stream must not wipe the live answer
  assert.equal($(".typing"), null);
  const replies = view.el.find(".reply");
  assert.equal(replies.length, 1);
  assert.equal(replies[0].find("STRONG")[0].textContent, "there");

  answers.chat_conversation=()=>({id:sent("chat_send").at(-1).conversationId,messages:[{role:"user",content:"hello"},{role:"assistant",content:"Hello **there**!"}]});
  finish({ text: "Hello **there**!" });
  await flush();
  view.sync();
  assert.equal(view.el.find(".reply").length, 1);
  assert.equal(view.el.find(".reply")[0].textContent, "Hello there!");
  assert.deepEqual(State.chatHistory.map((m) => m.role), ["user", "assistant"]);
  assert.ok(!$(".model-btn").disabled);
});

test("Codex uses the signed-in account without asking for an API key", async () => {
  answers.secret_present = false;
  answers.chat_models = (args) => args.provider === "codex" ? [{ id: "account-model", label: "My Codex model" }] : [];
  $(".model-btn").fire("click");
  await flush();
  const chip = view.el.find(".picker-chip").find((c) => c.textContent === "Codex");
  assert.ok(chip);
  chip.fire("click");
  await flush();
  assert.equal(State.settings.chatProvider, "codex");
  assert.deepEqual(sent("chat_models"), [{ provider: "codex" }]);
  assert.equal(sent("secret_present").length, 1, "only the initial Anthropic provider asked for a key");
  assert.equal(State.settings.chatModels.codex, undefined,"opening the catalog preserves the default automatic pet profile");
  assert.ok(models().includes("Automático · rápido ou raciocínio"));
  view.el.find(".picker-model").find(row=>row.textContent==="My Codex model").fire("click");
  assert.equal(State.settings.chatModels.codex,"account-model","an explicit manual choice is retained");
});

test("Codex login errors stay visible without switching to a paid API provider", async () => {
  State.settings = { ...State.settings, chatProvider: "codex" };
  answers.chat_models = () => { throw new Error("Sign in with codex login"); };
  $(".model-btn").fire("click");
  await flush();
  assert.match($(".picker-status").textContent, /codex login/);
  assert.equal(State.settings.chatProvider, "codex");
  assert.deepEqual(sent("secret_present"), []);
});

test("native CLI permissions are answered explicitly and command text stays plain", async () => {
  await flush();
  emit("agent-request", { id: "req-1", provider: "Codex", kind: "permission", detail: "echo '<script>hi</script>'" });
  const card = $(".cli-request");
  assert.ok(card);
  assert.match(card.textContent, /<script>hi<\/script>/);
  assert.equal(card.find("SCRIPT").length, 0);
  assert.deepEqual(sent("cli_agent_answer"), []);
  card.querySelector(".cli-allow").fire("click");
  await flush();
  assert.deepEqual(sent("cli_agent_answer"), [{ id: "req-1", answer: { allow: true, answers: {} } }]);
  assert.equal($(".cli-request"), null);
});

test("CLI questions retain their ids and answers, and expired cards disappear", async () => {
  await flush();
  emit("agent-request", { id: "req-2", provider: "Codex", kind: "question", detail: "", questions: [{ id: "destination", question: "Where should it go?" }] });
  $(".cli-request").querySelector(".chat-input").value = "/tmp/my-project";
  $(".cli-allow").fire("click");
  await flush();
  assert.deepEqual(sent("cli_agent_answer")[0], { id: "req-2", answer: { allow: true, answers: { destination: ["/tmp/my-project"] } } });
  emit("agent-request", { id: "req-3", provider: "Codex", kind: "permission", detail: "write" });
  emit("agent-request-ended", { id: "req-3" });
  assert.equal($(".cli-request"), null);
});

test("Antigravity selects models from its signed-in CLI account", async () => {
  State.settings = { ...State.settings, chatProvider: "antigravity" };
  answers.chat_models = [{ id: "claude-sonnet-4-6", label: "Claude Sonnet 4.6 (Thinking)" }];
  $(".model-btn").fire("click");
  await flush();
  assert.deepEqual(sent("secret_present"), []);
  assert.deepEqual(sent("chat_models"), [{ provider: "antigravity" }]);
  assert.equal(State.settings.chatModels.antigravity, undefined);
  view.el.find(".picker-model").find(row=>row.textContent==="Claude Sonnet 4.6 (Thinking)").fire("click");
  assert.equal(State.settings.chatModels.antigravity,"claude-sonnet-4-6");
});

test('a failed provider response remains visible after canonical history refresh without retrying',async()=>{
 State.settings={...State.settings,chatProvider:'codex'};
 answers.chat_conversation={id:'failed-code-response',messages:[],busy:false,turn:0};view.sync();await flush();view.sync();
 answers.chat_send=()=>{throw Error('Resposta sintética incompleta; não repetir automaticamente.');};
 $('.chat-input').value='Mostrar código';$('.chat-input').fire('input');$('.send-btn').fire('click');await flush();await flush();view.sync();
 emit('assistant-history-changed','codex');await flush();view.sync();
 assert.equal($('.chat-feedback').hidden,false);assert.match($('.chat-feedback').textContent,/Resposta sintética incompleta/);
 assert.equal(sent('chat_send').length,1);assert.deepEqual(State.chatHistory,[]);
 assert.equal(State.settings.chatProvider,'codex');
});

test('a floating session retains its failed response message after refresh and isolates it from another conversation',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'codex'};State.focusId='agent_codex';
 const a={petId:'agent_codex',provider:'codex',origin:'mochi',sessionId:'failed-floating'},b={...a,sessionId:'other-floating'};let floating,sends=0;
 const session=new SessionChat({history:async target=>({target,messages:[],busy:false,capabilities:{history:true,send:true,cancel:false}}),send:async()=>{sends++;throw Error('Resposta sintética incompleta.');}},()=>floating?.sync());
 floating=buildPrompt(()=>{},session);await session.select(a);await session.send('Mostrar código');await session.refresh();floating.sync();
 assert.equal(floating.el.querySelector('.chat-feedback').hidden,false);assert.match(floating.el.querySelector('.chat-feedback').textContent,/Resposta sintética incompleta/);assert.equal(sends,1);
 assert.deepEqual(session.snapshot.messages,[]);await session.select(b);floating.sync();assert.doesNotMatch(floating.el.querySelector('.chat-feedback').textContent,/Resposta sintética incompleta/);
});

test('a floating chat keeps an unsubmitted draft when the shared model is busy and retries only on a new click',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.focusId='ai_ollama';
 const target={petId:'ai_ollama',provider:'ollama',origin:'mochi',sessionId:'shared-engine'};
 let floating,release,attempts=0;
 const session=new SessionChat({
  history:async target=>({target,messages:[],busy:false,capabilities:{history:true,send:true,cancel:false}}),
  send:(target,query)=>Bridge.chatSend(query,null,target.provider,target.sessionId),
 },()=>floating?.sync());
 answers.chat_send=()=>{
  attempts++;
  if(attempts===1)return new Promise((_,reject)=>{release=()=>reject({code:'chatAdmissionBusy',message:'O recurso do modelo está ocupado.'});});
  return {text:'Sintético'};
 };
 floating=buildPrompt(()=>{},session);await session.select(target);
 const input=floating.el.querySelector('.chat-input'),send=floating.el.querySelector('.send-btn');
 const draft='  Mensagem  \n';
 input.value=draft;input.fire('input');send.fire('click');
 await flush();release();await flush();
 assert.equal(input.value,draft);
 assert.equal(send.disabled,false);
 assert.match(floating.el.querySelector('.chat-feedback').textContent,/ocupado/);
 assert.equal(floating.el.querySelector('.failed-request-review').hidden,true);
 assert.equal(attempts,1);
 send.fire('click');await flush();
 assert.equal(attempts,2);
 assert.equal(input.value,'');
 assert.deepEqual(sent('chat_send').map(({query})=>query),['Mensagem','Mensagem']);
});

test('an admission refusal does not replace newer typing in the floating chat',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.focusId='ai_ollama';
 const target={petId:'ai_ollama',provider:'ollama',origin:'mochi',sessionId:'shared-engine-edited'};
 let floating,release;
 const session=new SessionChat({
  history:async target=>({target,messages:[],busy:false,capabilities:{history:true,send:true,cancel:false}}),
  send:(target,query)=>Bridge.chatSend(query,null,target.provider,target.sessionId),
 },()=>floating?.sync());
 answers.chat_send=()=>new Promise((_,reject)=>{release=()=>reject({code:'chatAdmissionBusy',message:'O recurso do modelo está ocupado.'});});
 floating=buildPrompt(()=>{},session);await session.select(target);
 const input=floating.el.querySelector('.chat-input'),send=floating.el.querySelector('.send-btn');
 input.value='Original';input.fire('input');send.fire('click');await flush();
 input.value='Novo rascunho';input.fire('input');release();await flush();
 assert.equal(input.value,'Novo rascunho');
 assert.match(floating.el.querySelector('.failed-request-review').textContent,/Original/);
 assert.equal(send.disabled,false);
 assert.equal(sent('chat_send').length,1);
});

test("a CLI turn can be stopped without showing a failure screen", async () => {
  State.settings = { ...State.settings, chatProvider: "codex" };
  answers.chat_conversation={id:'stop-exact',messages:[],busy:false,turn:0};view.sync();await flush();view.sync();
  let reject;
  answers.chat_send = () => new Promise((_, no) => (reject = no));
  $(".chat-input").value = "run this task";$('.chat-input').fire('input');
  $(".send-btn").fire("click");
  await flush();
  view.sync();
  assert.equal($(".send-btn").disabled,true,'Stop is unavailable until the native turn identity is known');
  emit('chat-turn-state',{provider:'codex',conversationId:'stop-exact',turn:1,busy:true,query:'run this task'});view.sync();
  assert.equal($(".send-btn").title, "Stop");
  $(".send-btn").fire("click");
  await flush();
  assert.deepEqual(sent("chat_cancel"),[{provider:'codex',conversationId:'stop-exact',turn:1}]);
  reject(new Error("The CLI request was cancelled."));
  await flush();
  assert.equal(State.view, "prompt");
});


test("switching pets closes the old model picker and keeps each draft with its owner", async () => {
  State.settings = { ...State.settings, companionMode: true, chatProvider: "ollama", ollamaUrl: "http://localhost:11434" };
  State.focusId = "agent_codex";
  view.sync();
  let finishModels;
  answers.chat_models = () => new Promise(resolve => { finishModels = resolve; });
  $(".chat-input").value = "Codex draft";$('.chat-input').fire('input');
  $(".model-btn").fire("click");
  await flush();
  assert.deepEqual(chips(), ["Codex"]);
  State.focusId = "ai_ollama";
  view.sync();
  assert.equal($(".chat-input").value, "");
  assert.ok(!$(".chat-body").classList.contains("picking"));
  finishModels([{id:"late-codex-model",label:"Late Codex model"}]);
  await flush();
  assert.deepEqual(sent("save_settings"), [], "a stale model response cannot modify another pet's settings");
  $(".chat-input").value = "Ollama draft";$('.chat-input').fire('input');
  answers.chat_models = [{id:"local-model",label:"Local model"}];
  $(".model-btn").fire("click");
  await flush();
  assert.deepEqual(chips(), ["Ollama"]);
  State.focusId = "agent_codex";
  view.sync();
  assert.equal($(".chat-input").value, "Codex draft");
  assert.ok(!$(".chat-body").classList.contains("picking"));
  assert.equal(State.settings.chatProvider, "ollama", "pet navigation preserves the global voice provider");
});


test("restored CLI history and voice follow-ups belong to their exact pet",async()=>{
 State.settings={...DEFAULT_SETTINGS,companionMode:true,chatProvider:"ollama"};State.focusId="agent_codex";State.chatHistory=[];
 answers.chat_conversation=({provider})=>({id:`dialogue-${provider}`,messages:provider==="codex"?[{role:"user",content:"voice task"},{role:"assistant",content:"ready"}]:[]});
 view.sync();await flush();view.sync();assert.deepEqual(State.chatHistory.map(m=>m.content),["voice task","ready"]);
 State.focusId="agent_antigravity";State.chatHistory=[];view.sync();await flush();view.sync();assert.equal(State.chatHistory.length,0);
 State.focusId="agent_codex";view.sync();await flush();assert.equal(State.chatHistory.length,2);
 await flush();emit("assistant-history-changed","codex");await flush();assert.equal(State.chatHistory.length,2);
});

test("late history loading cannot resurrect a chat the user explicitly cleared",async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:"codex"};State.chatHistory=[];
 let finish;answers.chat_conversation=()=>new Promise(resolve=>finish=messages=>resolve({id:"old",messages}));
 view.sync();await flush();State.chatHistory=[];
 finish([{role:"user",content:"discarded task"}]);await flush();assert.deepEqual(State.chatHistory,[]);
});

test("different written pets work concurrently and keep streamed replies and Stop controls with their owners",async()=>{
 const finish=new Map(),native=new Map();answers.chat_send=({provider,query})=>new Promise(resolve=>finish.set(provider,reply=>{native.set(provider,[{role:'user',content:query},{role:'assistant',content:reply.text}]);resolve(reply);}));
 answers.chat_conversation=({provider})=>({id:`parallel-${provider}`,messages:native.get(provider)??[],busy:false,turn:native.has(provider)?provider==='codex'?1:2:0});
 State.settings={...DEFAULT_SETTINGS,companionMode:true,chatProvider:"ollama"};State.focusId="agent_codex";State.chatHistory=[];view.sync();await flush();view.sync();
 $(".chat-input").value="codex task";$('.chat-input').fire('input');$(".send-btn").fire("click");await flush();emit('chat-turn-state',{provider:'codex',conversationId:'parallel-codex',turn:1,busy:true,query:'codex task'});view.sync();
 assert.equal($(".send-btn").title,"Stop");
 State.focusId="agent_antigravity";State.chatHistory=[];view.sync();await flush();view.sync();
 assert.equal($(".chat-input").disabled,false);$(".chat-input").value="gravity task";$('.chat-input').fire('input');$(".send-btn").fire("click");await flush();emit('chat-turn-state',{provider:'antigravity',conversationId:'parallel-antigravity',turn:2,busy:true,query:'gravity task'});view.sync();
 assert.deepEqual(sent("chat_send").map(a=>a.provider),["codex","antigravity"]);
 emit("chat-delta",{provider:"codex",text:"codex progress"});
 emit("chat-delta",{provider:"antigravity",text:"gravity progress"});
 assert.match($(".chat-log").textContent,/gravity progress/);assert.doesNotMatch($(".chat-log").textContent,/codex progress/);
 State.focusId="agent_codex";view.sync();assert.match($(".chat-log").textContent,/codex progress/);
 $(".send-btn").fire("click");await flush();assert.deepEqual(sent("chat_cancel").at(-1),{provider:"codex",conversationId:'parallel-codex',turn:1});
 finish.get("antigravity")({text:"gravity done"});await flush();view.sync();assert.equal($(".send-btn").title,"Stop");assert.match($(".chat-log").textContent,/codex progress/);
 finish.get("codex")({text:"codex done"});await flush();view.sync();
 assert.deepEqual(State.chatHistoryFor("codex").map(m=>m.content),["codex task","codex done"]);
 assert.deepEqual(State.chatHistoryFor("antigravity").map(m=>m.content),["gravity task","gravity done"]);
 assert.equal(State.chatBusyProviders.size,0);
});

test("one Gravity pet selects every native model family without extra pets or API keys",async()=>{
 State.settings={...DEFAULT_SETTINGS,companionMode:true,chatProvider:"ollama"};State.focusId="agent_antigravity";view.sync();
 answers.chat_models=[{id:"gemini-example",label:"gemini-example"},{id:"claude-example",label:"claude-example"}];
 for(const model of ["gemini-example","claude-example"]){
  $(".model-btn").fire("click");await flush();assert.equal(sent("chat_models").at(-1).provider,"antigravity");
  view.el.find(".picker-model").find(row=>row.textContent===model).fire("click");assert.equal(State.settings.chatModels.antigravity,model);
 }
 assert.deepEqual(sent("secret_present"),[]);assert.equal(State.settings.chatModels['gemini-cli'],undefined);assert.equal(State.settings.chatModels['claude-cli'],undefined);
});

test("a monitor pet cannot silently submit a task to the globally selected AI",async()=>{
 State.settings={...DEFAULT_SETTINGS,companionMode:true,chatProvider:"codex"};State.focusId="agent_cursor";view.sync();
 $(".chat-input").value="must not run";$('.chat-input').fire('input');$(".send-btn").fire("click");await flush();
 assert.deepEqual(sent("chat_send"),[]);assert.equal($(".chat-bar").hidden,true);
 assert.match($(".pet-chat-unavailable").textContent,/sem chat integrado/);
});

test("a folder is validated and saved for its original pet even if the user switches pets while saving",async()=>{
 State.settings={...DEFAULT_SETTINGS,companionMode:true,chatProvider:"ollama",cliWorkspace:"/tmp/shared",cliWorkspaces:{antigravity:"/tmp/gravity"}};State.focusId="agent_codex";view.sync();
 $(".chat-folder").fire("click");$(".chat-folder-input").value="/tmp/codex";
 let finish;answers.assistant_set_workspace=()=>new Promise(resolve=>finish=resolve);
 $(".chat-folder-editor").find("BUTTON")[0].fire("click");await flush();
 State.focusId="agent_antigravity";view.sync();assert.equal($(".chat-folder-editor").hidden,true);
 finish("/tmp/codex");await flush();
 assert.deepEqual(sent("assistant_set_workspace"),[{provider:"codex",path:"/tmp/codex"}]);
 assert.equal(State.settings.cliWorkspaces.codex,"/tmp/codex");assert.equal(State.settings.cliWorkspaces.antigravity,"/tmp/gravity");assert.equal(State.settings.cliWorkspace,"/tmp/shared");
});

test("prepared service requests stay editable and never overwrite an existing user draft or auto-submit",async()=>{
 State.settings={...DEFAULT_SETTINGS,companionMode:true};State.focusId="agent_codex";view.sync();
 $(".chat-input").value="my own draft";$('.chat-input').fire('input');State.preparedChat={provider:"codex",source:"GitHub",text:"review CI"};view.sync();
 assert.equal($(".chat-input").value,"my own draft");assert.equal($(".prepared-chat").hidden,false);assert.deepEqual(sent("chat_send"),[]);
 $(".prepared-chat").fire("click");assert.equal($(".chat-input").value,"review CI");assert.equal(State.preparedChat,null);assert.deepEqual(sent("chat_send"),[]);
 $(".chat-input").value="";$('.chat-input').fire('input');State.preparedChat={provider:"codex",source:"n8n",text:"review flows"};view.sync();assert.equal($(".chat-input").value,"review flows");assert.equal(State.preparedChat,null);assert.deepEqual(sent("chat_send"),[]);
});

test('reset acknowledgement blocks only that pet and reset failures stay outside model messages',async()=>{
  State.settings={...State.settings,chatProvider:'codex'};State.replaceChatHistory('codex',[]);
  State.chatResettingProviders.add('codex');State.chatFeedback.set('codex','O pet ainda está a trabalhar.');view.sync();
  assert.ok($('.chat-input').disabled);assert.ok($('.send-btn').disabled);
  assert.equal($('.chat-feedback').textContent,'O pet ainda está a trabalhar.');
  $('.chat-input').value='não enviar';$('.chat-input').fire('input');$('.chat-input').fire('keydown',{key:'Enter'});await flush();
  assert.equal(sent('chat_send').length,0);assert.deepEqual(State.chatHistory,[]);
  State.settings={...State.settings,chatProvider:'antigravity'};view.sync();
  assert.equal($('.chat-input').disabled,false);assert.ok($('.chat-feedback').hidden);
  State.chatResettingProviders.clear();State.chatFeedback.clear();
});

test('a Codex attachment cannot be sent with Gravity and a late copy keeps its original owner',async()=>{
  answers.chat_send={text:'ok'};
  State.setFileContext('codex',{name:'private.txt',path:'/tmp/original-private.txt'});
  State.settings={...State.settings,chatProvider:'antigravity'};State.replaceChatHistory('antigravity',[]);State.clearDialogueContext('antigravity');view.sync();
  $('.chat-input').value='pedido Gravity';$('.chat-input').fire('input');$('.send-btn').fire('click');await flush();
  assert.equal(sent('chat_send').at(-1).provider,'antigravity');assert.equal(sent('chat_send').at(-1).context,null);
  const cid=(await import('../src/core/chat-dialogue.ts')).dialogueId('codex')??'fixture-codex';(await import('../src/core/chat-dialogue.ts')).rememberDialogue('codex',{id:cid,messages:[]});
  State.setFilesContext('codex',[{id:'private-1',name:'private.txt',path:'/tmp/inbox/private.txt',provider:'codex',conversationId:cid,sequence:1,kind:'file',size:3,entries:1}]);view.sync();
  assert.equal(State.droppedFile,null);assert.ok(!$('.chip-row').textContent.includes('private.txt'));
  State.settings={...State.settings,chatProvider:'codex'};State.replaceChatHistory('codex',[]);view.sync();
  assert.match($('.chip-row').textContent,/private.txt/);
  $('.chat-input').value='pedido Codex';$('.chat-input').fire('input');$('.send-btn').fire('click');await flush();
  assert.deepEqual(sent('chat_send').at(-1).context,{kind:'files',files:[{id:'private-1',name:'private.txt',path:'/tmp/inbox/private.txt',sequence:1}]});
  assert.equal(sent('chat_send').at(-1).provider,'codex');State.clearDialogueContext('codex');
});


test("service pets never restore or send through the global LLM fallback in either pet surface",async()=>{
 const owners=["integration_github","integration_n8n","integration_notion","integration_vercel","integration_resend","integration_calcom","integration_stripe"];
 await flush();calls.length=0;
 for(const cardsOnly of [false,true]){
  State.settings={...DEFAULT_SETTINGS,companionMode:!cardsOnly,chatProvider:"ollama"};State.petCardsOnly=cardsOnly;
  for(const pet of owners){State.focusId=pet;view.sync();await flush();view.sync();assert.equal($('.chat-bar').hidden,true);$('.chat-input').value='must not fall back';$('.send-btn').fire('click');await flush();}
 }
 State.petCardsOnly=false;
 assert.deepEqual(sent('chat_conversation'),[]);assert.deepEqual(sent('chat_models'),[]);assert.deepEqual(sent('pet_document_contexts'),[]);
 assert.equal(State.settings.chatProvider,"ollama");assert.deepEqual(sent("chat_send"),[]);
});

test("profile model and thinking effort are visible without opening the picker",async()=>{
 const {PetPreferences}=await import("../src/mochi/pet-preferences.ts");
 State.settings={...DEFAULT_SETTINGS,companionMode:true,chatProvider:"ollama",chatModels:{codex:"@default"}};State.focusId="agent_codex";
 PetPreferences.update({version:1,reasoningTerms:[],reasoningLength:1600,pets:{agent_codex:{name:"Codex",aliases:["codex"],provider:"codex",mode:"auto",fast:{model:"gpt-6-luna",effort:"low"},reasoning:{model:"gpt-6.1-sol",effort:"high"}}}});view.sync();
 assert.match($(".model-name").textContent,/gpt-6-luna.*low.*gpt-6.1-sol.*high/);assert.match($(".model-btn").getAttribute("aria-label"),/Automático/);
});

test('Ollama voice history is hydrated with a conversation id and written replies use that exact channel',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.chatHistory=[];
 answers.chat_conversation=()=>({id:'ollama-owned',messages:[{role:'user',content:'spoken'},{role:'assistant',content:'saved answer'}]});
 answers.chat_send={text:'written answer'};
 view.sync();await flush();view.sync();
 assert.deepEqual(State.chatHistory.map(m=>m.content),['spoken','saved answer']);
 $('.chat-input').value='continue in writing';$('.chat-input').fire('input');$('.send-btn').fire('click');await flush();
 assert.equal(sent('chat_send').at(-1).conversationId,'ollama-owned');
 assert.equal(sent('chat_send').at(-1).provider,'ollama');
});

test('conversation library searches within its captured pet and restores only after native acknowledgement',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.chatHistory=[];
 answers.chat_conversation=()=>({id:'current',messages:[{role:'user',content:'current'}]});
 answers.chat_conversations=[{id:'archived',provider:'ollama',title:'<private title>',preview:'old reply',created:1,updated:2,messageCount:2,current:false}];
 let finish;answers.chat_restore_conversation=()=>new Promise(resolve=>finish=resolve);
 view.sync();await flush();view.sync();
 $('.chat-library-toggle').fire('click');await flush();
 assert.match($('.chat-library-entry').textContent,/<private title>/);
 $('.chat-library-search').value='old';$('.chat-library-search').fire('input');await flush();
 assert.deepEqual(sent('chat_conversations').at(-1),{provider:'ollama',query:'old'});
 $('.chat-library-entry').fire('click');await flush();
 assert.equal(State.chatHistory[0].content,'current');
 finish({id:'archived',messages:[{role:'user',content:'old question'},{role:'assistant',content:'old reply'}]});await flush();view.sync();
 assert.deepEqual(State.chatHistory.map(m=>m.content),['old question','old reply']);assert.equal($('.chat-library').hidden,true);
});

test('late library search results never display another pet after navigation',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.chatHistory=[];view.sync();await flush();
 let finish;answers.chat_conversations=()=>new Promise(resolve=>finish=resolve);
 $('.chat-library-toggle').fire('click');await flush();
 State.settings={...State.settings,chatProvider:'codex'};view.sync();
 finish([{id:'archived',provider:'ollama',title:'private Ollama',preview:'private',created:1,updated:2,messageCount:2,current:false}]);await flush();
 assert.equal($('.chat-library').hidden,true);assert.equal(view.el.find('.chat-library-entry').length,0);
});

test('another window observes the exact active conversation, streams public text and stops its captured turn',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.chatHistory=[];
 let snapshot={id:'observed',messages:[],busy:false,turn:0};answers.chat_conversation=()=>snapshot;
 view.sync();await flush();view.sync();
 emit('chat-turn-state',{provider:'ollama',conversationId:'observed',turn:10,busy:true,query:'spoken question'});view.sync();
 assert.equal($('.chat-input').disabled,false);assert.equal($('.send-btn').textContent,'■');
 emit('chat-delta',{provider:'ollama',conversationId:'observed',turn:10,text:'public streamed answer'});view.sync();
 assert.match($('.chat-log').textContent,/spoken question/);assert.match($('.chat-log').textContent,/public streamed answer/);
 $('.send-btn').fire('click');await flush();assert.deepEqual(sent('chat_cancel').at(-1),{provider:'ollama',conversationId:'observed',turn:10});
 snapshot={id:'observed',turn:10,busy:false,messages:[{role:'user',content:'spoken question'},{role:'assistant',content:'finished'}]};
 emit('chat-turn-state',{provider:'ollama',conversationId:'observed',turn:10,busy:false,query:''});await flush();view.sync();
 assert.equal($('.chat-input').disabled,false);assert.equal(State.chatBusyProviders.has('ollama'),false);
 assert.equal(view.el.find('.reply').length,1);assert.match($('.chat-log').textContent,/finished/);
 assert.equal(sent('chat_send').length,0);
});

test('opening midway hydrates busy state and stream while old turn events cannot stop the newer observation',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama'};State.chatHistory=[];
 answers.chat_conversation=()=>({id:'midway',messages:[],busy:true,turn:20,query:'question in progress',stream:'answer so far'});
 view.sync();await flush();view.sync();
 assert.equal($('.chat-input').disabled,false);assert.match($('.chat-log').textContent,/answer so far/);
 emit('chat-turn-state',{provider:'ollama',conversationId:'midway',turn:21,busy:true,query:'newer question'});view.sync();
 emit('chat-delta',{provider:'ollama',conversationId:'midway',turn:21,text:'newer answer'});
 emit('chat-delta',{provider:'ollama',conversationId:'wrong-archive',turn:21,text:'private other conversation'});
 emit('chat-turn-state',{provider:'ollama',conversationId:'midway',turn:20,busy:false,query:''});view.sync();
 assert.equal($('.chat-input').disabled,false);assert.match($('.chat-log').textContent,/newer answer/);
 assert.doesNotMatch($('.chat-log').textContent,/private other conversation/);
 $('.send-btn').fire('click');await flush();assert.equal(sent('chat_cancel').at(-1).turn,21);
});

test('the pet composer keeps Shift Enter and IME confirmation in the draft',async()=>{
 answers.chat_conversation={id:'explicit-multiline',messages:[],busy:false,turn:0};view.sync();await flush();
 const input=$('.chat-input');assert.equal(input.tagName,'TEXTAREA');input.value='Rascunho multilinha';
 assert.equal(input.fire('keydown',{key:'Enter',shiftKey:true,isComposing:false}).defaultPrevented,false);
 assert.equal(input.fire('keydown',{key:'Enter',shiftKey:false,isComposing:true}).defaultPrevented,false);
 await flush();assert.equal(sent('chat_send').length,0);assert.equal(input.value,'Rascunho multilinha');
 answers.chat_send={text:'Resposta sintética'};
 assert.equal(input.fire('keydown',{key:'Enter',shiftKey:false,isComposing:false}).defaultPrevented,true);
 await flush();assert.equal(sent('chat_send').length,1);
});
test('a refused stop is visible on its own pet and keeps the next draft',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'codex'};State.chatFeedback.clear();
 answers.chat_conversation={id:'stop-error',messages:[],busy:true,turn:37,query:'Pedido em curso'};
 answers.chat_cancel=()=>{throw Error('Interrupção sintética recusada');};view.sync();await flush();view.sync();
 $('.chat-input').value='Próximo pedido';$('.chat-input').fire('input');assert.equal($('.chat-input').disabled,false);
 $('.send-btn').fire('click');await flush();view.sync();
 assert.equal(State.chatFeedback.get('codex'),'Interrupção sintética recusada');assert.match($('.chat-feedback').textContent,/sintética recusada/);
 assert.equal($('.chat-input').value,'Próximo pedido');assert.equal(sent('chat_send').length,0);
});
test('inline chat captures every original ID and retains all current siblings after response',async()=>{
 const {rememberDialogue}=await import('../src/core/chat-dialogue.ts');const cid='collection-inline';rememberDialogue('codex',{id:cid,messages:[]});State.settings={...State.settings,chatProvider:'codex'};State.clearAllDialogueContexts();
 const a={id:'a',name:'same.txt',path:'/inbox/a',provider:'codex',conversationId:cid,sequence:1,kind:'file',size:3,entries:1},b={...a,id:'b',path:'/inbox/b'};let active=[a,b],finish;
 answers.chat_conversation=()=>({id:cid,messages:[],busy:false});answers.pet_document_contexts=()=>active;answers.chat_send=()=>new Promise(r=>finish=r);
 State.setFilesContext('codex',active);view.sync();await flush();view.sync();$('.chat-input').value='Read both';$('.chat-input').fire('input');$('.send-btn').fire('click');await flush();
 assert.deepEqual(sent('chat_send').at(-1).context.files.map(a=>a.id),['a','b']);active=[...active,{...a,id:'c',path:'/inbox/c'}];State.setFilesContext('codex',active);finish({text:'synthetic'});await flush();assert.deepEqual(State.filesFor('codex').map(a=>a.id),['a','b','c']);assert.equal(sent('pet_document_clear').length,0);
});
test('inline removal targets one ID while leaving the sibling selected and never starts inference',async()=>{
 const {rememberDialogue}=await import('../src/core/chat-dialogue.ts');const cid='remove-inline';rememberDialogue('codex',{id:cid,messages:[]});State.settings={...State.settings,chatProvider:'codex'};State.clearAllDialogueContexts();
 const a={id:'a',name:'same.txt',path:'/inbox/a',provider:'codex',conversationId:cid,sequence:1,kind:'file',size:3,entries:1};let active=[a,{...a,id:'b',path:'/inbox/b'}];answers.chat_conversation=()=>({id:cid,messages:[],busy:false});answers.pet_document_contexts=()=>active;answers.pet_document_remove=({attachmentId})=>{active=active.filter(a=>a.id!==attachmentId);};
 State.setFilesContext('codex',active);view.sync();view.el.find('button').find(b=>b.textContent==='Retirar').fire('click');await flush();view.sync();assert.deepEqual(sent('pet_document_remove'),[{provider:'codex',conversationId:cid,attachmentId:'a'}]);assert.deepEqual(State.filesFor('codex').map(a=>a.id),['b']);assert.equal(sent('chat_send').length,0);
});

test('inline native approvals submit the explicit choice with the original conversation target',async()=>{
 await flush();const target={petId:'agent_codex',provider:'codex',origin:'mochi',sessionId:'native-choice-cid',conversationId:'native-choice-cid'};
 emit('agent-request',{id:'inline-native-choice',provider:'codex',kind:'permission',detail:'Synthetic command',target,nativeChoices:[{id:'inline-once',scope:'once',label:'Permitir uma vez',allow:true},{id:'inline-session',scope:'session',label:'Permitir nesta sessão',allow:true}]});const card=$('.cli-request');const controls=card.find('button');controls.find(b=>b.dataset.nativeChoice==='inline-session').fire('click');await flush();assert.deepEqual(sent('cli_agent_answer').at(-1),{id:'inline-native-choice',answer:{allow:true,answers:{},nativeChoice:'inline-session'},target});assert.equal($('.cli-request'),null);
});

test('inline typed MCP forms submit multiple captured values without including an omitted field',async()=>{
 await flush();const target={petId:'agent_codex',provider:'codex',origin:'mochi',sessionId:'typed-form-cid',conversationId:'typed-form-cid'};
 emit('agent-request',{id:'typed-inline',provider:'codex',kind:'question',nativeForm:'mcp',detail:'MCP fixture',target,questions:[{id:'many',question:'Multiple',inputType:'multi',required:true,options:[{label:'First',value:'first-id'},{label:'Second',value:'second-id'}]},{id:'optional',question:'Optional',inputType:'text',required:false}]});const card=$('.cli-request');const inputs=card.find('input');inputs[0].checked=true;inputs[1].checked=true;card.find('button').find(b=>b.classList.contains('cli-allow')).fire('click');await flush();assert.deepEqual(sent('cli_agent_answer').at(-1),{id:'typed-inline',answer:{allow:true,answers:{many:['first-id','second-id']}},target});assert.equal($('.cli-request'),null);
});

test('inline memory review preserves the unsent draft and uses a separate explicit one-use data decision',async()=>{
 State.settings={...DEFAULT_SETTINGS,chatProvider:'ollama',companionMode:false,chatModels:{ollama:'fixture-free'}};State.clearDialogueContext('ollama');const cid='inline-memory-cid',record={id:'inline-note',revision:2,owner:{petId:'ai_ollama',scope:{kind:'pet'}},kind:'note',title:'Inline memory',content:'<img onerror=grant()> private fixture',sensitivity:'sensitive',provenance:'explicitUser',retention:'untilDeleted',createdAt:1,updatedAt:1,observedAt:1,expiresAt:null};
 answers.chat_conversation={id:cid,messages:[],busy:false};answers.pet_memory_list=({request})=>({owner:request.owner,revision:'catalogue',items:request.owner.scope.kind==='pet'?[{entry:record,available:true}]:[],hasMore:false,nextOffset:null});answers.pet_memory_context_prepare=args=>({token:'inline-native-token',proposal:{schemaVersion:1,petId:'ai_ollama',conversationId:cid,destination:{kind:'server',provider:'ollama',endpoint:'http://127.0.0.1:11434/v1/chat/completions',model:'fixture-free'},question:args.query,records:[record],preparedAt:Date.now(),expiresAt:Date.now()+60000,requiredConsent:'thisRequest',nativeAccountCoverage:'nativeCredentialSnapshotNotExposed',requestContextHash:'a'.repeat(64),dispatchCoverage:{schemaVersion:1,kind:'exactNativeEndpoint',endpoints:['http://127.0.0.1:11434/v1/chat/completions'],providerInternalsObserved:false,modelSemantics:'requestedModelServerInternalsUnobserved',toolsContainmentObserved:false}}});answers.chat_send={text:'Accepted fixture response'};
 view=buildPrompt(()=>{});view.sync();await flush();view.sync();view.el.find('button').find(b=>b.textContent==='Consultar recordações').fire('click');await flush();const choose=view.el.find('input').find(i=>i.getAttribute('aria-label')==='Selecionar recordação Inline memory revisão 2');choose.checked=true;choose.fire('change');const input=$('.chat-input');input.value='Question with selected data';input.fire('input');view.sync();$('.send-btn').fire('click');await flush();view.sync();assert.equal(sent('chat_send').length,0);assert.equal(input.value,'Question with selected data');assert.ok(!State.chatHistory.some(m=>m.content===input.value));assert.equal(view.el.find('img').length,0);const approve=view.el.find('button').find(b=>b.textContent==='Autorizar dados e enviar');assert.equal(approve.disabled,true);approve.fire('click');await flush();assert.equal(sent('chat_send').length,0);const consent=view.el.find('input').find(i=>i.getAttribute('aria-label')==='Autorizar dados no âmbito deste pedido');consent.checked=true;consent.fire('change');approve.fire('click');await flush();assert.equal(sent('chat_send').length,1);assert.deepEqual(sent('chat_send')[0].memoryDecision,{token:'inline-native-token',consent:'thisRequest'});assert.equal(sent('chat_send')[0].conversationId,cid);assert.equal(sent('chat_send')[0].selectedModel,'fixture-free');assert.equal(sent('pet_memory_context_prepare')[0].query,'Question with selected data');assert.ok(!JSON.stringify(sent('chat_send')).includes(record.content));
});


test("a stored subscription shows its review state without looking up an API key or catalog", async () => {
  State.settings = {
    ...State.settings,
    chatProvider: "google",
    chatModels: { google: "saved-model" },
    chatSubscriptions: { google: true },
  };
  $(".model-btn").fire("click");
  await flush();
  assert.match($(".picker-status").textContent, /Revê a ligação/);
  assert.deepEqual(sent("secret_present"), []);
  assert.deepEqual(sent("chat_models"), []);
  assert.deepEqual(sent("save_settings"), []);
  assert.equal(State.settings.chatModels.google, "saved-model");
});
