import {scopedSessionSummary,type ScopedSessionSummary} from '../core/scoped-session-summary';
import {petObservation} from '../core/pet-observability';
import {PetObservability,observePetObservability} from '../core/pet-observability-resource';
import {PetPreferences} from '../mochi/pet-preferences';
import { providerForPill } from "../core/providers";
import {sessionLabel} from '../core/pet-sessions';
// Island views — DOM ports of IslandViewContent.swift. Paddings, font sizes,
// colours and wording are copied from the Swift views so both platforms read
// identically.

import { h, svg, clear, dot } from "./dom";
import { ICONS } from "./icons";
import { Ticker } from "./ticker";
import { State, type AgentTask } from "../core/state";
import { washRGBA, type IslandViewName, type Wash } from "../core/layout";
import { createMiniBot, pruneMiniBots } from "../mochi/minibots";
import { buildPrompt } from "./chat";
import { buildChoose, buildUpload, buildUploading, buildMail } from "./upload";
import { renderIntegrationCard, type IntegrationCardDetail, type IntegrationCardHooks } from "./integrations";
import { highlightRow, listRows, openRow } from "./github";
import { pillDefinition, sessionSubtitle } from "../core/pills";
import {
  PlanCard, buildPlanPill, claudePillVisible, codexPillVisible, planCardOpen, refreshCodexPlanUsage,
} from "./usage";
import { buildDiffCard } from "./diff";
import { lastTextStep } from "../core/diff";
import { Bridge } from "../core/bridge";
import { buildRecap } from "./recap";
import { buildWardrobe } from "./wardrobe";
import { buildUpdate } from "./update";
import { buildWhatsNew } from "./whatsnew";
import { buildLaunch } from "./launch";
import { buildSpotifyPill, type SpotifyPillHost } from "./spotify";
import {buildSpotyCard} from "./spoty-audio";
import { SPOTIFY_ID } from "../core/spotify";
import { buildWhatsAppCard } from "./whatsapp";
import { WHATSAPP_ID } from "../core/whatsapp";
import { MAIL_ID } from "../core/mail";
import { buildMailCard } from "./mail";
import type { Outfit, OutfitSelection } from "../mochi/wardrobe";
import { language, t, tl, type Msg } from "../i18n/i18n";
import type { ViewCommand } from "../island/shortcuts";
import {approvalContext,canAnswerApproval,type ApprovalContext} from '../core/approval-presentation';
import {buildPetOverview} from './pet-overview';

export interface ViewActions {
  setView(v: IslandViewName): void;
  /** "Cancel" on a dropped file: forgets it and goes back home. */
  cancelDrop(): void;
  collapse(): void;
  /** Folds a waiting card to the compact island without answering it. */
  foldApproval(): void;
  setFocus(id: string): void;
  openTerminal(): void;
  /** The ↗ button: opens whatever the focused pill points at. */
  openTarget(): void;
  openUrl(url: string): void;
  decide(d: "allow" | "deny",context:ApprovalContext,interaction?:{trusted:boolean;detail:number}): void;
  /** Answers the question Claude Code asked: question text → chosen label. */
  answer(answers: Record<string, string | string[]>,context:ApprovalContext): void;
  /** Hands the pending request back to the terminal. */
  answerInTerminal(context:ApprovalContext): void;
  toggleSound(): void;
  setVolume(v: number): void;
  setAutoClose(seconds: number): void;
  openSettingsWindow(): void;
  openPetSettings?(id:string):void;
  blip(): void;
  /** Wardrobe click: keeps the outfit ("auto" and "none" included). */
  chooseOutfit(selection: OutfitSelection): void;
  /** Wardrobe hover: shows an outfit on Mochi without keeping it; null ends it. */
  previewOutfit(outfit: Outfit | null): void;
  /** The island takes the keyboard (a text field in a card) or gives it back. */
  keyboard(on: boolean): void;
  /** Something is being typed in a card: the island stays open until it is sent or cleared. */
  holdOpen(on: boolean): void;
  /** A Claude Code session was started from the launch card: Mochi is pleased, the island folds. */
  launched(): void;
}

export interface ViewHost {
  el: HTMLElement;
  sync(): void;
  /** Called when the view becomes active, for views with a text field. */
  focus?(): void;
  /** Called every frame while the view is on screen. True = needs another frame. */
  tick?(nowMs: number): boolean | void;
  /** Ctrl+O / Ctrl+E while the view is on screen (island/shortcuts.ts). */
  command?(command: ViewCommand, diffId?: number): void;
}

// ── Shared pieces ─────────────────────────────────────────────────────────────

function card(wash: Wash, ...children: (Node | string)[]): HTMLElement {
  const el = h("div", { class: wash ? "card wash" : "card" }, ...children);
  if (wash) el.style.setProperty("--wash", washRGBA(wash));
  return el;
}

function btn(
  label: string | Msg,
  kind: "primary" | "secondary",
  onClick: () => void,
  kbd?: string,
): HTMLElement {
  return h(
    "button",
    { class: `btn ${kind}`, onclick: onClick },
    h("span", { text: label }),
    kbd ? h("span", { class: "kbd", text: kbd }) : null,
  );
}

/** AgentWho — coloured dot + task name + grey label. */
function agentWho(task: AgentTask | null, label: string): HTMLElement {
  const row = h("div", { class: "who-row" });
  if (task) {
    row.append(dot(task.color, 8), h("span", { class: "n", text: task.name }));
  }
  row.append(h("span", { text: label }));
  if(task?.sessionId&&!['approval','question'].includes(State.view))row.append(h('span',{class:'session-source',text:sessionLabel(task),title:task.sessionCwd??''}));
  return row;
}

function approvalOrigin():HTMLElement {
  const req=State.pendingApproval;
  if(!req)return h('div');
  const label=sessionLabel({sessionId:req.sessionId,sessionTitle:req.sessionTitle,sessionCwd:req.cwd,sessionOwned:req.owned});
  return h('div',{class:'session-origin',title:`${label}\n${req.cwd??''}`},h('span',{text:label}),h('span',{text:req.cwd??''}));
}

function stack(padLeft: number, padRight: number, ...children: Node[]): HTMLElement {
  const el = h("div", { class: "stack" }, ...children);
  el.style.padding = `4px ${padRight}px 4px ${padLeft}px`;
  return el;
}

// ── Header ────────────────────────────────────────────────────────────────────

export function buildHeader(actions: Pick<ViewActions,'setView'|'blip'|'collapse'|'toggleSound'>,sessionInfo?:(pet:string)=>ScopedSessionSummary): ViewHost {
  let sessionOwner='',sessionEpoch=0,sessionPending=false,sessionError='';
  const infoFor=(pet:string)=>sessionInfo?.(pet)??scopedSessionSummary(petObservation(PetObservability.snapshot,pet),!!PetObservability.error,PetPreferences.config?.pets[pet]?.provider);
  const tabHome = h("button", { class: "tab", title: tl("Overview"), onclick: () => go("overview") }, svg(ICONS.house, 13));
  const tabChat = h("button", { class: "tab", title: tl("Ask"), onclick: () => go("prompt") }, svg(ICONS.bubble, 13));
  const tabDrop = h("button", { class: "tab", title: tl("Drop"), onclick: () => go("upload") }, svg(ICONS.plus, 13));
  // A new Claude Code session, in a project, from here (Mac: the terminal tab).
  const tabLaunch = h(
    "button",
    { class: "tab", title: tl("New Claude Code session"), onclick: () => go("launch") },
    svg(ICONS.terminal, 17, { stroke: 1.7 }),
  );

  const expandChat=h('button',{title:'Expandir conversa numa janela flutuante','aria-label':'Expandir conversa',onclick:()=>{
    const task=State.focusTask;if(!task)return;
    const session=State.view!=='prompt'&&task.sessionId&&task.sessionBackend?{id:task.sessionId,backend:task.sessionBackend,title:task.sessionTitle??'',cwd:task.sessionCwd??'',steps:task.steps.slice(-64).map(s=>s.slice(0,2048)),finalLine:(task.finalLine??'').slice(0,16000)}:undefined;
    void Bridge.petChatOpen(task.id,session).catch(error=>{State.chatFeedback.set(State.chatProvider,String(error));State.notify();});
  }},svg(ICONS.arrowUpRight,13));
  const gearBtn = h("button", { class:'header-settings',title: tl("Settings"), onclick: () => go("settings") }, svg(ICONS.gear, 14));
  const closeBtn = h("button", { class: "close-card", title: tl("Close"), "aria-label": tl("Close"), onclick: () => actions.collapse() }, svg(ICONS.xmark, 12));
  const soundBtn = h("button", { title: tl("Mute"), onclick: () => actions.toggleSound() }, svg(ICONS.speakerOn, 14));
  // Plan usage pills (off by default): before the gear, Claude first, as on the Mac.
  const claudePill = buildPlanPill(false);
  const codexPill = buildPlanPill(true);
  const companionName = h("span", { class: "companion-owner" });
  const sessionsButton=h('button',{class:'session-picker',title:'Consultar e escolher sessões deste pet',onclick:()=>void openSessions()});
  const planPills = h("div", { class: "plan-pills" }, claudePill.el, codexPill.el);
  let codexShown = false;

  function syncSessionControl(){
    const task=State.focusTask,owner=task?.id??'';
    if(owner!==sessionOwner){sessionOwner=owner;sessionEpoch++;sessionPending=false;sessionError='';}
    const info=task?infoFor(task.id):undefined;
    sessionsButton.hidden=!task||(!providerForPill(task.id)&&!['workspace','agent','ai'].includes(pillDefinition(task.id)?.category??''));
    sessionsButton.disabled=sessionPending;sessionsButton.setAttribute('aria-busy',String(sessionPending));
    sessionsButton.textContent=sessionPending?'A abrir…':sessionError?'Tentar novamente':info?.label??'Sessões';sessionsButton.dataset.stale=String(!!info?.stale);
    sessionsButton.title=[sessionError,info?.detail??'Não há contagem verificada neste cabeçalho.',info?.kind==='library'?'Consultar esta biblioteca no chat':'Consultar sessões e conversas deste pet'].filter(Boolean).join('\n');
    sessionsButton.setAttribute('aria-label',`Consultar sessões de ${task?.name??'pet'} · ${info?.label??'Contagem por confirmar'} · ${sessionError||info?.detail||''}`);
  }
  async function openSessions(){
    syncSessionControl();const task=State.focusTask;if(!task||sessionPending)return;
    const pet=task.id,kind=infoFor(pet).kind,ticket=++sessionEpoch;
    sessionPending=true;sessionError='';syncSessionControl();
    try{
      if(kind==='library'){if(await Bridge.petChatOpen(pet,undefined,true)!==true)throw Error('notOpened');}
      else await Bridge.petPanelOpen(360,50,pet,'sessions');
    }catch{if(ticket===sessionEpoch&&State.focusId===pet)sessionError='Não foi possível abrir as sessões. Tenta novamente.';}
    finally{if(ticket===sessionEpoch&&State.focusId===pet){sessionPending=false;syncSessionControl();}}
  }

  function go(v: IslandViewName) {
    actions.blip();
    if(v==='prompt'&&State.settings.companionMode&&State.focusId){
      void Bridge.petChatOpen(State.focusId).catch(error=>{State.chatFeedback.set(State.chatProvider,String(error));State.notify();});
      return;
    }
    actions.setView(v);
  }

  const el = h(
    "div",
    { id: "header" },
    h("div", { class: "tabs" }, tabHome, tabChat, tabDrop, tabLaunch),
    h("div", { class: "header-actions" }, sessionsButton,expandChat,companionName, planPills, gearBtn, soundBtn, closeBtn),
  );
  const headerActions = el.lastElementChild as HTMLElement;
  const visible=()=>el.isConnected&&!document.hidden&&State.mode==='expanded'&&!!State.focusTask&&State.focusId!==SPOTIFY_ID&&(typeof el.getClientRects!=='function'||el.getClientRects().length>0);
  observePetObservability(visible,()=>{if(visible())syncSessionControl();});

  return {
    el,
    sync() {
      if(visible())void PetObservability.refresh();
      const v = State.view;
      closeBtn.hidden = false;
      expandChat.hidden=!State.settings.companionMode || !State.focusTask || State.focusId===SPOTIFY_ID;
      tabHome.classList.toggle("on", v === "overview" || v === "empty");
      const ownChat = State.focusId!==SPOTIFY_ID&&(!(State.settings.companionMode || State.petCardsOnly) || providerForPill(State.focusId ?? undefined) != null);
      tabChat.hidden = tabDrop.hidden = !ownChat;
      tabChat.classList.toggle("on", v === "prompt");
      tabDrop.classList.toggle("on", v === "upload");
      tabLaunch.hidden = State.focusId !== "integration_claude" || State.settings.companionMode;
      tabLaunch.classList.toggle("on", v === "launch");
      gearBtn.classList.toggle("on", v === "settings");
      clear(gearBtn);
      gearBtn.append(v === "settings" ? svg(ICONS.gearFill, 18) : svg(ICONS.gearLine, 18, { stroke: 1.6 }));
      clear(soundBtn);
      soundBtn.append(svg(State.settings.soundEnabled ? ICONS.speakerOn : ICONS.speakerOff, 14));
      companionName.hidden = !State.settings.companionMode;
      companionName.textContent = State.focusTask?.name ?? "Mochi";
      companionName.style.color = State.focusTask?.color ?? "inherit";
      syncSessionControl();
      closeBtn.style.display = State.pendingApproval ? "none" : "";
      syncPlanPills();
      el.style.opacity = v === "confused" ? "0" : "1";
    },
  };

  function syncPlanPills() {
    const claudeOn = claudePillVisible() && (!State.settings.companionMode || State.focusId === "agent_claude");
    const codexOn = codexPillVisible() && (!State.settings.companionMode || State.focusId === "agent_codex");
    claudePill.el.style.display = claudeOn ? "" : "none";
    codexPill.el.style.display = codexOn ? "" : "none";
    planPills.classList.toggle("on", claudeOn || codexOn);
    // Both pills: the right side tightens so it still clears the screen edge.
    headerActions.classList.toggle("both-plans", claudeOn && codexOn);
    if (claudeOn) claudePill.sync();
    if (codexOn) codexPill.sync();
    // Codex is asked when its pill comes into view (stale answers only).
    const shown = codexOn && State.mode === "expanded";
    if (shown && !codexShown) refreshCodexPlanUsage();
    codexShown = shown;
  }
}

// ── Overview ──────────────────────────────────────────────────────────────────

export function buildOverview(actions: Pick<ViewActions,'setFocus'|'openTarget'|'blip'|'openSettingsWindow'|'openPetSettings'|'keyboard'|'holdOpen'>): ViewHost {
  // Boot settings arrive after the island is constructed. Choose the surface
  // during sync so the first window also receives the companion dashboard.
  const pet=buildPetOverview(actions),legacy=buildLegacyOverview(actions);
  for(const view of [pet,legacy]){view.el.classList.remove('view');view.el.classList.add('overview-surface');}
  const el=h('div',{class:'view overview-host'},pet.el,legacy.el);
  const current=()=>State.settings.companionMode?pet:legacy;
  return {el,sync(){pet.el.hidden=!State.settings.companionMode;legacy.el.hidden=State.settings.companionMode;current().sync();},tick:now=>current().tick?.(now),command:command=>current().command?.(command)};
}

function buildLegacyOverview(actions: Pick<ViewActions,'setFocus'|'openTarget'|'blip'|'openSettingsWindow'|'keyboard'|'holdOpen'>): ViewHost {
  /** The diff open in the left card (a FileDiff id), as activeDiffId on macOS. */
  let activeDiffId: number | null = null;
  const closeDiff = () => {
    if (activeDiffId == null) return;
    activeDiffId = null;
    State.notify();
  };
  const ticker = new Ticker((diffId) => {
    actions.blip();
    activeDiffId = diffId;
    State.notify();
  });
  const who = h("div", { class: "who" });
  const tickerBody = h("div", { class: "card-body" }, who, ticker.el);
  const leftBody = h("div", { class: "left-body" });
  const jump = h(
    "button",
    { class: "icon-btn jump", title: tl("Open"), onclick: () => actions.openTarget() },
    svg(ICONS.arrowUpRight, 12),
  );
  const left = card(null, leftBody, jump);
  const pills = h("div", { class: "pills" });
  const right = card(null, pills);
  // Opened from a plan pill in the header: stands in for the left card.
  const plan = new PlanCard();
  let planTimer: number | null = null;
  // Spotify's card and pill are kept and updated in place: the progress bar
  // runs on, and a slider being dragged must not be rebuilt under the pointer.
  const spotifyCard = buildSpotyCard();
  let spotifyPill: SpotifyPillHost | null = null;
  // WhatsApp's card too: its reply field keeps the draft and the keyboard while messages arrive.
  // Mail's card too (classic Outlook): the search field keeps its text and the keyboard.
  const mailCard = buildMailCard({ keyboard: (on) => actions.keyboard(on) });
  const whatsappCard = buildWhatsAppCard({
    openSettings: () => actions.openSettingsWindow(),
    keyboard: (on) => actions.keyboard(on),
    holdOpen: (on) => actions.holdOpen(on),
  });

  const el = h("div", { class: "view overview" },
    h("div", { class: "left" }, left),
    h("div", { class: "right" }, right),
  );

  let pillIds = "";
  let detail: IntegrationCardDetail | null = null;
  let lastFocus: string | null = null;
  let mode: "ticker" | "card" | "plan" | "diff" | "spotify" | "whatsapp" | "mail" | null = null;
  let cardKey = "";
  /** The list row highlighted at the last sync, to scroll only when it moves. */
  let shownSelection: number | null = null;

  // Leaving the overview or folding the island closes the diff, as on macOS.
  State.subscribe(() => {
    if (activeDiffId != null && (State.view !== "overview" || State.mode !== "expanded")) {
      activeDiffId = null;
    }
  });
  // Escape steps back out of the diff before it closes the island.
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key !== "Escape" || activeDiffId == null || State.view !== "overview") return;
      e.stopImmediatePropagation();
      closeDiff();
    },
    true,
  );

  const hooks: IntegrationCardHooks = {
    get detail() {
      return detail;
    },
    openDetail(deploymentId) {
      detail = { deploymentId };
      cardKey = "";
      State.notify();
    },
    closeDetail() {
      detail = null;
      cardKey = "";
      State.notify();
    },
    openSettings: () => actions.openSettingsWindow(),
  };

  /** The countdowns move every 30 s while a card is open, and only then. */
  function syncPlanTimer(open: boolean) {
    const stop = () => {
      if (planTimer != null) window.clearInterval(planTimer);
      planTimer = null;
    };
    if (!open) return stop();
    if (planTimer != null) return;
    planTimer = window.setInterval(() => {
      if (planCardOpen() && State.mode === "expanded") State.notify();
      else stop();
    }, 30_000);
  }

  return {
    el,
    tick(nowMs: number) {
      if (mode !== "ticker") return false;
      ticker.tick(nowMs);
      return ticker.animating;
    },
    command(command) {
      if (command === "openSelection") {
        // Ctrl+O: what a click on the highlighted row does.
        if (mode !== "card" || State.cardSelection == null) return;
        openRow(listRows(leftBody)[State.cardSelection]);
        return;
      }
      // Ctrl+E (⌘E, islandToggleDiff): closes the diff that is open, else
      // opens the focused pill's latest edit.
      if (activeDiffId != null) {
        closeDiff();
        return;
      }
      const task = State.focusTask;
      const diffs = task ? State.diffsFor(task.id) : undefined;
      const last = diffs?.[diffs.length - 1];
      if (last?.id == null) return;
      activeDiffId = last.id;
      State.notify();
    },
    sync() {
      const task = State.focusTask;
      const focusKey=task?JSON.stringify([task.id,task.sessionBackend,task.sessionId]):null;
      if (focusKey !== lastFocus) {
        lastFocus = focusKey;
        detail = null;
        activeDiffId = null;
        cardKey = "";
        mode = null;
      }

      // A workspace or agent pill with a live session keeps the ticker; every
      // other pill shows its own card, exactly like IntegrationCardView.
      const sessionActive = task != null && hasSessionTicker(task);

      const planOpen = planCardOpen();
      if (mode === "plan" && !planOpen) {
        mode = null;
        cardKey = "";
      }
      syncPlanTimer(planOpen);

      // A diff that has since been dropped (cap, expiry, session end) just closes.
      const diff = task && activeDiffId != null ? State.findDiff(task.id, activeDiffId) : null;
      if (!diff) activeDiffId = null;

      if (planOpen) {
        if (mode !== "plan") {
          clear(leftBody);
          leftBody.append(plan.el);
          mode = "plan";
        }
        plan.sync();
      } else if (task && diff) {
        const key = `diff~${task.id}~${diff.id}`;
        if (key !== cardKey) {
          cardKey = key;
          mode = "diff";
          clear(leftBody);
          leftBody.append(buildDiffCard(diff, {
            dismiss: () => {
              actions.blip();
              closeDiff();
            },
            open: (path) => void Bridge.openFileInVSCode(path),
          }));
        }
      } else if (task && sessionActive) {
        if (mode !== "ticker") {
          clear(leftBody);
          leftBody.append(tickerBody);
          mode = "ticker";
          cardKey = "";
        }
        clear(who);
        // The agent's name is already the pill's: the label says what kind of
        // pill it is, as on the Mac (PillDefinition.sessionSubtitle).
        who.append(
          dot(task.color, 7),
          h("span", { class: "name", text: task.name }),
          h("span", { class: "tool", text: task.sessionId?sessionLabel(task):t(sessionSubtitle(task.id)),title:task.sessionCwd??'' }),
        );
        if (task.steps.length > 1) {
          who.append(h("span", {
            class: "count",
            text: `${Math.min(task.stepIndex + 1, task.steps.length)}/${task.steps.length}`,
          }));
        }
        ticker.sync(task);
      } else if (task && task.id === SPOTIFY_ID) {
        // Its own card for every state: playing, idle, not installed.
        if (mode !== "spotify") {
          clear(leftBody);
          leftBody.append(spotifyCard.el);
          mode = "spotify";
          cardKey = "";
        }
        spotifyCard.sync();
      } else if (task && task.id === MAIL_ID) {
        if (mode !== "mail") {
          clear(leftBody);
          leftBody.append(mailCard.el);
          mode = "mail";
          cardKey = "";
        }
        mailCard.sync();
      } else if (task && task.id === WHATSAPP_ID) {
        // Its own card in every state: not linked, no message, conversations, one open.
        if (mode !== "whatsapp") {
          clear(leftBody);
          leftBody.append(whatsappCard.el);
          mode = "whatsapp";
          cardKey = "";
        }
        whatsappCard.sync();
      } else if (task) {
        const info = State.integrations[task.id];
        const key = [
          language(), task.id, task.color, detail != null, detail?.deploymentId, task.state, task.steps.join("|"),
          info?.loaded, info?.error, info?.configured,
          JSON.stringify(info?.data ?? {}),
        ].join("~");
        if (key !== cardKey) {
          cardKey = key;
          mode = "card";
          clear(leftBody);
          leftBody.append(renderIntegrationCard(task, hooks));
        }
      }

      jump.style.display = detail || mode === "plan" || mode === "diff" ? "none" : "";

      // Ctrl+↓ Ctrl+↑ walk the open GitHub list (cardItemCount / cardSelection).
      const rows = mode === "card" ? listRows(leftBody) : [];
      State.cardItemCount = rows.length;
      if (State.cardSelection != null && State.cardSelection >= rows.length) State.cardSelection = null;
      highlightRow(rows, State.cardSelection, State.cardSelection !== shownSelection);
      shownSelection = State.cardSelection;

      const others = State.otherTasks;
      const pillKey = others.map((t) => `${t.id}:${t.color}:${t.pillBadge ?? ""}`).join("|");
      if (pillKey !== pillIds) {
        pillIds = pillKey;
        clear(pills);
        spotifyPill = null;
        for (const t of others) {
          if (t.id === SPOTIFY_ID) {
            spotifyPill = buildSpotifyPill(t, () => actions.setFocus(t.id));
            pills.append(spotifyPill.el);
          } else {
            pills.append(buildPill(t, actions));
          }
        }
        pruneMiniBots();
      }
      spotifyPill?.sync();
    },
  };
}

/**
 * IntegrationCardView.agentSessionActive: a workspace tool or an agent — or
 * any other tagged agent — with something going on.
 */
export function hasSessionTicker(task: AgentTask): boolean {
  // A pill made for an agent's session (Gemini CLI, Codex… not declared) only
  // exists while that session does: it keeps the ticker from the first event.
  if (task.source === "agent" && !task.isIntegration) return true;
  const category = pillDefinition(task.id)?.category;
  const isSession = category === "workspace" || category === "agent" ||
    (category == null && task.id.startsWith("agent_"));
  return isSession && (task.state !== "idle" || task.steps.length > 0);
}

function buildPill(task: AgentTask, actions: Pick<ViewActions,'setFocus'>): HTMLElement {
  const label = task.id === "integration_claude" ? pillDefinition(task.id)!.name : task.name;
  const canvas = createMiniBot(task, 24);
  const pill = h(
    "div",
    { class: "pill", onclick: () => actions.setFocus(task.id) },
    canvas,
    h("span", { class: "lbl", text: label }),
  );
  pill.style.borderColor = `${task.color}24`;
  pill.addEventListener("mouseenter", () => {
    pill.style.background = `${task.color}2e`;
    pill.style.borderColor = `${task.color}8c`;
    pill.style.boxShadow = `0 2px 10px ${task.color}59`;
    (pill.querySelector(".lbl") as HTMLElement).style.color = lighten(task.color, 0.3);
  });
  pill.addEventListener("mouseleave", () => {
    pill.style.background = "";
    pill.style.borderColor = `${task.color}24`;
    pill.style.boxShadow = "";
    (pill.querySelector(".lbl") as HTMLElement).style.color = "";
  });

  if (task.pillBadge) {
    const colors = { approval: "#F5A524", finished: "#22C55E", error: "#F4505E" } as const;
    const icons = { approval: ICONS.bang, finished: ICONS.check, error: ICONS.xmark } as const;
    const inner = h("i", { style: `background:${colors[task.pillBadge]}` }, svg(icons[task.pillBadge], 6, { stroke: task.pillBadge === "finished" ? 3 : 0 }));
    const badge = h("div", { class: "pill-badge" }, inner);
    badge.style.boxShadow = `0 0 4px ${colors[task.pillBadge]}99`;
    pill.append(badge);
  }
  return pill;
}

function lighten(hex: string, amount: number): string {
  const v = parseInt(hex.replace("#", ""), 16);
  const c = [(v >> 16) & 255, (v >> 8) & 255, v & 255].map((x) =>
    Math.min(255, Math.round(x + amount * 255)),
  );
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}

// ── Empty ─────────────────────────────────────────────────────────────────────

function buildEmpty(actions: ViewActions): ViewHost {
  const body = h(
    "div",
    { class: "stack", style: "padding:0 18px 0 118px;flex-direction:row;align-items:center;gap:16px" },
    h(
      "div",
      { style: "display:flex;flex-direction:column;gap:5px" },
      h("div", { class: "title", text: tl("Nothing running right now.") }),
      h("div", { class: "sub", text: tl("Drop a file or window, or ask me anything.") }),
    ),
    h("div", { class: "grow" }),
    btn(tl("Ask Claude"), "primary", () => actions.setView("prompt")),
  );
  return { el: h("div", { class: "view" }, card(null, body)), sync() {} };
}

// ── Approval ──────────────────────────────────────────────────────────────────

/** How long a fresh permission card ignores clicks on its buttons. */
const CLICK_GUARD_MS = 600;

/**
 * The ⌃ in the corner of a waiting card: folds the island to its compact size
 * and leaves the request waiting — nothing is answered (Mac #290). Opening the
 * island again brings the card back.
 */
function foldButton(actions: Pick<ViewActions,'foldApproval'>): HTMLElement {
  return h(
    "button",
    { class: "icon-btn fold", title: tl("Later — keep it waiting"), onclick: () => actions.foldApproval() },
    svg(ICONS.chevronUp, 8, { stroke: 2.4 }),
  );
}

export function buildApproval(actions: Pick<ViewActions,'decide'|'answerInTerminal'|'foldApproval'>): ViewHost {
  const who = h("div");
  const code = h("div", { class: "code" });
  const row = h("div", { class: "actions" });
  const feedback=h('p',{class:'approval-feedback',role:'status'});
  const body = stack(116, 16, who, code, row, feedback);
  body.classList.add("approval-stack");
  body.style.paddingTop = "0";
  body.style.paddingBottom = "0";
  const el = h("div", { class: "view" },
    card("amber", body, foldButton(actions)));
  let rowKey = "";
  // The card pops up under a cursor that was busy with something else: a click
  // meant for the window underneath must not land on Allow. Clicks in the first
  // moments after a new request appears are ignored.
  let shownAt = 0;
  let wasReady=false,guardTimer:number|null=null;
  const interactive=(context:ApprovalContext)=>canAnswerApproval(context,State.pendingApproval,el.isConnected&&el.classList.contains('on')&&State.mode==='expanded'&&State.view===context.view&&State.focusId===context.petId)&&!State.pendingApproval?.answering;
  const guarded = (context:ApprovalContext,d: "allow" | "deny") => (event?:MouseEvent) => {
    if (performance.now() - shownAt < CLICK_GUARD_MS||!interactive(context)) return;
    actions.decide(d,context,{trusted:event?.isTrusted??false,detail:event?.detail??0});
  };
  const inTerminal = (context: ApprovalContext) => {
    if (performance.now() - shownAt < CLICK_GUARD_MS) return;
    actions.answerInTerminal(context);
  };
  return {
    el,
    sync() {
      const req=State.pendingApproval;
      if(!req){clear(row);feedback.hidden=true;return;}
      const context=approvalContext(req,'approval'),key=JSON.stringify([context.requestId,context.sessionId,context.petId]);
      const changed=key!==rowKey;
      if(changed||wasReady!==!!req.presentationReady){
        shownAt=performance.now();if(guardTimer!==null)window.clearTimeout(guardTimer);
        guardTimer=window.setTimeout(()=>{guardTimer=null;if(canAnswerApproval(context,State.pendingApproval,true))State.notify();},CLICK_GUARD_MS+1);
      }
      wasReady=!!req.presentationReady;
      clear(who);
      const approvalTask=State.tasks.find(t=>t.id===State.pendingApproval?.pillId)??State.focusTask;
      who.append(agentWho(approvalTask, t("needs permission")),approvalOrigin());
      // The whole point of approving here rather than in the terminal: this line
      // is the command, the file path or the URL being authorised, not just the
      // name of the tool asking.
      code.textContent = State.pendingApproval?.command || State.pendingApproval?.tool || "…";
      // Preserve nodes within one request; replace them for a new identity so
      // a delayed old activation can never dispatch against another request.
      if(changed){rowKey=key;clear(row);row.append(btn(tl('Deny'),'secondary',guarded(context,'deny'),'N'),btn(tl('Allow once'),'primary',guarded(context,'allow'),'Y'));
        row.append(btn(tl("Reply in terminal"), "secondary", () => {
          if (interactive(context)) inTerminal(context);
        }));
      }
      for(const button of row.querySelectorAll('button'))button.disabled=!req.presentationReady||!!req.answering||performance.now()-shownAt<CLICK_GUARD_MS;
      feedback.textContent=req.feedback||(!req.presentationReady?'A apresentar o pedido…':'Este hook só aprova esta chamada. Para opções de sessão ou memorização, responde no terminal.');feedback.hidden=!feedback.textContent;
    },
  };
}

// ── Question ──────────────────────────────────────────────────────────────────

function buildQuestion(actions: ViewActions): ViewHost {
  const who = h("div");
  const title = h("div", { class: "title question-text" });
  const row = h("div", { class: "actions options" });
  const fold = foldButton(actions);
  const feedback=h('p',{class:'approval-feedback',role:'status'});
  const el = h("div", { class: "view" }, card("cyan", stack(116, 16, who, title, row,feedback), fold));

  // Where we are in the request on screen: which question, what is answered so
  // far, and what is ticked in a pick-several question.
  let requestId = "";
  let index = 0;
  let answers: Record<string, string | string[]> = {};
  let picked = new Set<string>();
  // The buttons are only rebuilt when what they show changes: rebuilding them
  // between a mouse-down and a mouse-up would swallow the click.
  let rowKey = "";

  const interactive=(context:ApprovalContext)=>canAnswerApproval(context,State.pendingApproval,el.isConnected&&el.classList.contains('on')&&State.mode==='expanded'&&State.view===context.view&&State.focusId===context.petId)&&!State.pendingApproval?.answering;
  const next = (question: string, answer: string | string[], total: number,context:ApprovalContext) => {
    if(!interactive(context))return;
    answers[question] = answer;
    picked = new Set();
    if (index + 1 >= total) actions.answer({...answers},context);
    else {index += 1;State.notify();}
  };

  return {
    el,
    sync() {
      const questions = State.pendingApproval?.questions;
      feedback.textContent=State.pendingApproval?.feedback??(State.pendingApproval&&!State.pendingApproval.presentationReady?'A apresentar o pedido…':'');feedback.hidden=!feedback.textContent;
      clear(who);
      // Only a request that is waiting can be folded away and come back.
      fold.style.display = State.pendingApproval ? "" : "none";

      // A question that arrived as a notification has nothing to pick from.
      if (!questions) {
        who.append(agentWho(State.focusTask, t("is asking a question")));
        const task = State.focusTask;
        title.textContent = (task && lastTextStep(task.steps)) ?? t("Claude needs an answer.");
        if (rowKey !== "terminal") {
          rowKey = "terminal";
          clear(row);
          row.append(h("div", { class: "sub", text: tl("Answer it in your terminal.") }));
        }
        return;
      }

      if (State.pendingApproval!.requestId !== requestId) {
        requestId = State.pendingApproval!.requestId;
        index = 0;
        answers = {};
        picked = new Set();
      }
      const q = questions[Math.min(index, questions.length - 1)];
      const context=approvalContext(State.pendingApproval!,'question'),shownIndex=index;
      const asking = questions.length > 1
        ? t("is asking ({index} of {total})", { index: index + 1, total: questions.length })
        : t("is asking");
      who.append(agentWho(State.focusTask, asking),approvalOrigin());
      title.textContent = q.question;
      title.title = q.question;

      const key = `${requestId}:${index}:${[...picked].join("|")}:${State.pendingApproval!.presentationReady}:${State.pendingApproval!.answering}`;
      if (rowKey === key) return;
      rowKey = key;
      clear(row);
      for (const option of q.options) {
        const on = picked.has(option.label);
        const button = btn(option.label, on ? "primary" : "secondary", () => {
          if(!interactive(context)||index!==shownIndex)return;
          if (!q.multiSelect) {
            next(q.question, option.label, questions.length,context);
            return;
          }
          if (on) picked.delete(option.label);
          else picked.add(option.label);
          State.notify();
        });
        if (option.description) button.title = option.description;
        (button as HTMLButtonElement).disabled=!State.pendingApproval!.presentationReady||!!State.pendingApproval!.answering;
        row.append(button);
      }
      if (q.multiSelect) {
        const done = btn(tl("Done"), "primary", () => {
          if (index===shownIndex&&picked.size > 0) next(q.question, [...picked], questions.length,context);
        });
        if (picked.size === 0) done.classList.add("off");
        (done as HTMLButtonElement).disabled=!State.pendingApproval!.presentationReady||!!State.pendingApproval!.answering;
        row.append(done);
      }
      row.append(
        h("button", {
          class: "link-btn",
          style: "color:#8e939c",
          text: tl("Answer in terminal"),
          disabled:!State.pendingApproval!.presentationReady||!!State.pendingApproval!.answering,
          onclick: () => {if(interactive(context))actions.answerInTerminal(context);},
        }),
      );
    },
  };
}

// ── Error ─────────────────────────────────────────────────────────────────────

function buildError(actions: ViewActions): ViewHost {
  const who = h("div");
  const title = h("div", { class: "title" });
  const detail = h("div", { class: "detail" });
  const row = h("div", { class: "actions" },
    btn(tl("Retry"), "primary", () => actions.setView(State.defaultView())),
    btn(tl("Open in n8n"), "secondary", () => actions.openUrl("")),
  );
  const el = h("div", { class: "view" }, card("red", stack(116, 16, who, title, detail, row)));
  return {
    el,
    sync() {
      const task = State.focusTask;
      clear(who);
      // agentWho already shows an agent's name: its label is just the kind.
      const whoLabel = task?.source === "n8n" ? "n8n" : task?.source === "agent" ? t("Agent") : "Claude Code";
      who.append(agentWho(task, whoLabel));
      title.textContent = task?.source === "n8n" ? t("Workflow stopped.") : t("Session stopped on an error.");
      detail.textContent = (task && lastTextStep(task.steps)) ?? t("No detail available.");
    },
  };
}

// ── Finished ──────────────────────────────────────────────────────────────────

function buildFinished(actions: ViewActions): ViewHost {
  const who = h("div");
  const title = h("div", { class: "title one-line" });
  const open = btn(tl("Open terminal"), "primary", () => actions.openTerminal());
  const row = h("div", { class: "actions" },
    open,
    btn(tl("OK"), "secondary", () => actions.collapse()),
  );
  const el = h("div", { class: "view" }, card("green", stack(116, 16, who, title, row)));
  return {
    el,
    sync() {
      clear(who);
      const agent = State.focusTask?.source === "agent";
      who.append(agentWho(State.focusTask, agent ? t("finished") : t("Claude Code finished")));
      // The final message, else the last step that is not a diff (FinishedView).
      const task = State.focusTask;
      title.textContent = task?.finalLine || (task && lastTextStep(task.steps)) || t("Session finished");
      // Sessions from the Claude desktop app live there, not in a terminal.
      const label = task?.id === "agent_claude-desktop" ? t("Open Claude") : t("Open terminal");
      const span = open.firstElementChild as HTMLElement;
      if (span.textContent !== label) span.textContent = label;
    },
  };
}

// ── Confused ──────────────────────────────────────────────────────────────────

function buildConfused(): ViewHost {
  const body = h(
    "div",
    { class: "stack", style: "padding:0 18px 0 128px" },
    h("div", { class: "title", text: tl("Too many hits at once.") }),
    h("div", { class: "sub", text: tl("Give me a sec — back to work in three seconds.") }),
  );
  return { el: h("div", { class: "view" }, card("pink", body)), sync() {} };
}

// ── Note ──────────────────────────────────────────────────────────────────────

function buildNote(): ViewHost {
  const title = h("div", { class: "title" });
  const el = h("div", { class: "view" }, card(null, h("div", { class: "stack", style: "padding:0 18px 0 98px" }, title)));
  return {
    el,
    sync() {
      title.textContent = State.noteMessage ?? "";
    },
  };
}

// ── In-island settings ────────────────────────────────────────────────────────

function buildSettings(actions: ViewActions): ViewHost {
  const soundSwitch = h("button", { class: "switch", onclick: () => actions.toggleSound() });
  const volume = h("input", {
    type: "range", min: "0", max: "0.2", step: "0.005",
    oninput: (e: Event) => actions.setVolume(Number((e.target as HTMLInputElement).value)),
  }) as HTMLInputElement;
  const autoLabel = h("span", {});
  const segButtons = [10, 15, 30].map((s) =>
    h("button", { onclick: () => actions.setAutoClose(s) }, `${s}s`),
  );
  const claudeBadge = h("span", { class: "status-badge" });
  const apiBadge = h("span", { class: "status-badge" });

  const rows = h(
    "div",
    { class: "settings-rows" },
    h("div", { class: "settings-row" }, soundSwitch, h("span", { text: tl("Sound") }), volume),
    h(
      "div",
      { class: "settings-row" },
      svg(ICONS.timer, 12),
      autoLabel,
      h("div", { class: "seg" }, ...segButtons),
    ),
    h(
      "div",
      { class: "settings-row", style: "gap:14px" },
      claudeBadge,
      apiBadge,
      h("div", { class: "grow" }),
      h("button", {
        class: "link-btn",
        style: "color:#8e939c;font-size:11.5px",
        text: tl("Settings…"),
        onclick: () => actions.openSettingsWindow(),
      }),
    ),
  );

  const el = h("div", { class: "view" },
    card(null, h("div", { class: "stack", style: "padding:14px 16px 14px 84px" }, rows)));

  return {
    el,
    sync() {
      const s = State.settings;
      soundSwitch.classList.toggle("on", s.soundEnabled);
      volume.value = String(s.soundVolume);
      volume.style.opacity = s.soundEnabled ? "1" : "0.4";
      autoLabel.textContent = t("Auto-close · {seconds}s", { seconds: Math.round(s.autoCloseInterval) });
      segButtons.forEach((b, i) => b.classList.toggle("on", s.autoCloseInterval === [10, 15, 30][i]));
      clear(claudeBadge);
      claudeBadge.append(
        dot(s.hooksInstalled ? "#22C55E" : "#F4505E", 6),
        h("span", { text: "Claude Code" }),
      );
      clear(apiBadge);
      apiBadge.append(dot("#F4505E", 6), h("span", { text: "API" }));
    },
  };
}

// ── Placeholders filled in later stages ───────────────────────────────────────

function buildPlaceholder(title: Msg, sub: string): ViewHost {
  const body = h(
    "div",
    { class: "stack", style: "padding:0 18px 0 118px" },
    h("div", { class: "title", text: title }),
    h("div", { class: "sub", text: sub }),
  );
  return { el: h("div", { class: "view" }, card(null, body)), sync() {} };
}

// ── Registry ──────────────────────────────────────────────────────────────────

export function buildViews(
  actions: ViewActions,
  onChatHeightChange: () => void,
  options: {cardsOnly?: boolean} = {},
): Map<IslandViewName, ViewHost> {
  const map = new Map<IslandViewName, ViewHost>();
  // The Linux card runtime never instantiates the legacy gallery, its ticker,
  // plan timer, pill list or keyboard listeners.
  map.set("overview", options.cardsOnly ? buildPetOverview(actions) : buildOverview(actions));
  map.set("empty", buildEmpty(actions));
  map.set("approval", buildApproval(actions));
  map.set("question", buildQuestion(actions));
  map.set("error", buildError(actions));
  map.set("finished", buildFinished(actions));
  map.set("confused", buildConfused());
  map.set("note", buildNote());
  if (!options.cardsOnly) map.set("settings", buildSettings(actions));
  map.set("prompt", buildPrompt(onChatHeightChange,undefined,()=>actions.setView('choose')));
  map.set("upload", buildUpload());
  map.set("uploading", buildUploading());
  map.set("choose", buildChoose(actions));
  map.set("recap", buildRecap(actions));
  map.set("wardrobe", buildWardrobe(actions));
  map.set("update", buildUpdate());
  map.set("whatsNew", buildWhatsNew());
  map.set("launch", buildLaunch(actions));
  // Not in the Windows v1: sending a file by email, window attach + web result.
  map.set("mail", buildMail(actions));
  map.set("searching", buildPlaceholder(tl("Claude is searching…"), ""));
  map.set("result", buildPlaceholder(tl("Result"), ""));
  return map;
}
