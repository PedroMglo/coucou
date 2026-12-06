import {receiveDocumentDrop,documentBatchMessage} from '../core/document-collection';
import {refreshDocumentState} from '../core/document-state';
import {taskPet} from "../mochi/tasks";
import { emitToWindow } from "../core/bridge";
// The island: DOM shell, sizing animation, Mochi placement, mouse handling.
// Mirrors IslandRootView.swift + IslandWindowController.swift.

import { FrameLoop } from "../core/frame-loop";
import { Tracked, Spring, clamp } from "../core/anim";
import { Bridge, IS_TAURI, onDragDrop, onEvent } from "../core/bridge";
import {
  CLOSED_BOT_D, CLOSED_H, closedContent, closedIsland, closedWidth, type ClosedContent,
} from "../core/closed";
import {
  EXPANDED_CORNER, EXPANDED_W, NOTCH_W, PANEL_H, PANEL_W,
  ROUNDED_CORNER, VIEW_LAYOUTS, botGlowColor, botGlowOpacity, botPosition, chatPromptHeight,
  islandSize,
  QUESTION_PICKER_H,
  type BotEmoteName, type IslandMode, type IslandViewName,
} from "../core/layout";
import { Sound } from "../core/sound";
import { State } from "../core/state";
import { providerForPill } from "../core/providers";
import {dialogueId} from '../core/chat-dialogue';
import { SPOTIFY_ID, Spotify, islandDances } from "../core/spotify";
import { BotEngine, hexToRGB } from "../mochi/engine";
import { Greeting } from "../mochi/greeting";
import { createMiniBot, pruneMiniBots, syncMiniBotStates, tickMiniBots } from "../mochi/minibots";
import { SeasonCache, parseOutfit } from "../mochi/wardrobe";
import { UploadCanvas } from "../upload/canvas";
import { USC, UploadSeq, uploadProgressCurve } from "../upload/sequence";
import { dominantPct, planColor } from "../core/plan";
import { language, tl } from "../i18n/i18n";
import { claudeCompactPillVisible, closePlanCard, openPlanColor, planCardOpen } from "../views/usage";
import { buildHeader, buildViews, type ViewActions, type ViewHost } from "../views/views";
import { h } from "../views/dom";
import { IslandStateMachine } from "./fsm";
import {CardLifecycle} from './card-lifecycle';
import { refreshHookPills } from "./integrations";
import { restoreAlertFocus } from "./hooks";
import { DesktopLink } from "./desktop";
import type { ViewCommand } from "./shortcuts";
import { DRAG_THRESHOLD } from "../mochi/desktop-logic";
import {buildPetCardHeader} from '../views/pet-card-header';
import {initializeRequestDestinations,requestDestinations} from '../core/request-destinations';
import {presentRequest} from './request-routing';
import {sameSession} from '../core/session-chat';
import {cardPresentation,registerCardPresentation} from '../core/card-presentation';
import {approvalContext,sameApproval,canAnswerApproval,presentApproval,type ApprovalContext} from '../core/approval-presentation';
import {handoffPendingApproval} from './hooks';
import { Updates } from "./update";
import { UPDATE_BLUE, showsUpdateHint } from "../whats-new/whats-new";

const BOT_OVERHANG = 40;
const UPDATE_BLUE_RGB = hexToRGB(UPDATE_BLUE);
const CLAUDE_DESKTOP_ID = "agent_claude-desktop";
/** Extra canvas on each side of Mochi, for the witch hat's brim and the Santa hat's tip. */
const BOT_SIDE = 24;
/** Same margin as the Rust hit test (src-tauri/src/island.rs). */
const HIT_MARGIN = 14;

/** The views with a text field: the island takes the keyboard while one is on. */
const TYPING_VIEWS: ReadonlySet<IslandViewName> = new Set(["prompt", "launch"]);

/** The three views the drop sequence owns; leaving them stops the engine. */
const UPLOAD_VIEWS: ReadonlySet<IslandViewName> = new Set(["upload", "uploading", "choose"]);

/** Seconds between the drop and the moment the progress bar starts filling. */
const PRE_PROGRESS = USC.T_PROG_START - USC.T_DROP;

const modeOrder = (m: IslandMode) => (m === "hidden" ? 0 : m === "compact" ? 1 : 2);

export class Island {
  readonly fsm: IslandStateMachine | CardLifecycle;
  /** Mochi on the desktop: his life cycle and the drag out of the island. */
  readonly desktop: DesktopLink;

  private root: HTMLElement;
  private islandEl!: HTMLElement;
  private clipEl!: HTMLElement;
  private contentEl!: HTMLElement;
  private viewsEl!: HTMLElement;
  private botCanvas!: HTMLCanvasElement;
  private botGlow!: HTMLElement;
  private greetingCanvas: HTMLCanvasElement | null = null;
  private miniGrid: HTMLElement | null = null;
  private clockEl!: HTMLElement;
  private clockTimer?: number;
  /** The closed island's one line (core/closed.ts), and what it last showed. */
  private closedEl!: HTMLElement;
  private closedDot!: HTMLElement;
  private closedText!: HTMLElement;
  private closedKey = "";
  /** Width of the closed island for what it shows now. */
  private closedW = 120;
  /** Mochi's little life in the closed island: where he looks, and until when
   *  the loop runs for what he is doing (a blink, a glance). */
  private closedLook = { x: 0, y: 0 };
  private closedAwakeUntil = 0;
  private closedLife: number | null = null;
  /** The size the window was last folded to, so a new one is only sent on a change. */
  private collapsedTo = { w: 0, h: 0 };
  private countdown!: HTMLElement;
  private wakeStrip: HTMLElement | null = null;
  private compactPlan!: HTMLElement;
  private compactPlanDot!: HTMLElement;
  private compactPlanLabel!: HTMLElement;

  private header!: ViewHost;
  private views!: Map<IslandViewName, ViewHost>;
  private approvalEpoch=0;
  private approvalOpening:{context:ApprovalContext;generation:number;promise:Promise<boolean>}|null=null;
  private approvalLatest:{context:ApprovalContext;generation:number}|null=null;
  private uploadCanvas!: UploadCanvas;
  /** The sessions listed on the drop card while a file is over it. */

  private width = new Tracked(NOTCH_W);
  private height = new Tracked(0);
  private radius = new Tracked(ROUNDED_CORNER);
  private botCx = new Spring(46);
  private botCy = new Spring(16);
  private botSize = new Spring(10);

  private engine = new BotEngine();
  private greeting: Greeting | null = null;
  private greetingShown = false;
  private seasons = new SeasonCache();

  private frames = new FrameLoop((dt, now) => this.renderFrame(dt, now), (error) => {
    this.dirty = true;
    console.error("Coucou island frame failed", error);
  });
  private dirty = true;
  private canvasPx = 0;
  /** The pixel ratio Mochi's bitmap was sized for: it changes with the monitor. */
  private canvasDpr = 0;

  // Rust starts the window at full size so the launch greeting has room.
  private collapsed = false;
  private collapseTimer: number | null = null;
  private wasInIsland = false;
  /** A reply is being typed in a card (WhatsApp): the island stays open. */
  private holdingOpen = false;
  /** Last shape handed to Rust for the click-through test. */
  private pushedRect = { x: -1, y: -1, w: -1, h: -1 };

  // Bot hover → love (IslandWindowController.botHoverIn)
  private botHovering = false;
  private botHoverTimer: number | null = null;
  private lastLoveTime = 0;
  private botHoverStart = { x: 0, y: 0 };

  private confusedRecovery: number | null = null;
  private prevViewBeforeConfused: IslandViewName = "overview";
  private keyboardView = '';
  private manualOpening=false;
  private cardIngesting=0;
  private cardDocumentHolds=new Map<string,Set<string>>();
  private cardPetPointer=new Map<string,{context:number;inside:boolean}>();
  private cardHasDecision(){return !!State.pendingApproval||requestDestinations.size>0||State.tasks.some(t=>['approval','question'].includes(t.state));}
  private cardHasHold(){return this.cardHasDecision()||State.fileDragOver||this.cardIngesting>0||!!this.cardDocumentHolds.get(State.focusId??'')?.size;}

  /** The launch greeting ended, or the island came out of hidden — two of the
   *  moments the Monday recap may open (see src/recap/recap.ts). */
  onGreetingDone: (() => void) | null = null;
  onWake: (() => void) | null = null;

  /** Where a press on Mochi started: moving past DRAG_THRESHOLD drags him out. */
  private botPress: { x: number; y: number } | null = null;

  /** The next reveal from hidden makes no peek (music starting, as on macOS). */
  private silentReveal = false;

  /** Drop sequence bookkeeping: last tick played, and whether the ✓ has fired. */
  private uploadTens = 0;
  private uploadDone = false;
  private dragHeight:number|null=null;
  private dragOwner:{provider:string;conversationId:string|undefined;pet:string|null}|null=null;

  constructor(root: HTMLElement, private readonly presentation: {cardsOnly?: boolean} = {}) {
    this.root = root;
    this.fsm = this.cardsOnly ? new CardLifecycle(()=>this.cardHasHold()) : new IslandStateMachine();
    if(this.cardsOnly)registerCardPresentation(()=>JSON.stringify([State.focusId,State.view,State.chatProvider,State.fileFor(State.chatProvider)?.conversationId||dialogueId(State.chatProvider),State.fileFor(State.chatProvider)?.sequence,State.focusTask?.sessionId,State.lastActivity]));
    if(this.cardsOnly)void onEvent<{pillId:string;context:string;holding:boolean}>('pet-card-document-hold',value=>{
      if(!value.pillId||!value.context||typeof value.holding!=='boolean')return;
      const holds=this.cardDocumentHolds.get(value.pillId)??new Set<string>();
      if(value.holding)holds.add(value.context);else holds.delete(value.context);
      if(holds.size)this.cardDocumentHolds.set(value.pillId,holds);else this.cardDocumentHolds.delete(value.pillId);
      if(!value.holding&&State.focusId===value.pillId&&this.fsm instanceof CardLifecycle)this.fsm.refreshHold();
    });
    if(this.cardsOnly)void onEvent<{pillId:string;context:number;inside:boolean}>('pet-card-pointer',value=>{
      if(!value.pillId||!Number.isSafeInteger(value.context)||value.context<1||typeof value.inside!=='boolean')return;
      const old=this.cardPetPointer.get(value.pillId);if(old&&value.context<old.context)return;
      if(old&&value.context===old.context&&old.inside===false&&value.inside)return;
      this.cardPetPointer.set(value.pillId,{context:value.context,inside:value.inside});
      if(this.fsm instanceof CardLifecycle&&this.fsm.manual&&State.mode==='expanded'&&State.focusId===value.pillId)this.fsm.setPetInside(value.inside);
    });
    if (!this.cardsOnly) this.greeting = new Greeting();
    void onEvent("companions-hide-popup", () => { if (this.cardsOnly || State.settings.companionMode) this.collapse(); });
    void onEvent<{pet:string;target?:import('../core/session-chat').SessionTarget;requestId?:string;sourceContext?:string}>('pet-chat-presented',({pet,target,requestId,sourceContext})=>{
      if(this.cardsOnly&&(!target&&!sourceContext||sourceContext&&sourceContext!==cardPresentation()))return;
      if(requestId){const current=requestDestinations.get(requestId);if(!current||!target||!sameSession(current.target,target))return;}
      if(target){
        const provider=providerForPill(State.focusId??undefined);
        const current=target.origin==='mochi'?(State.fileFor(provider??State.chatProvider)?.conversationId||dialogueId(provider??State.chatProvider)):State.focusTask?.sessionId;
        if(provider!==target.provider||current!==target.sessionId)return;
      }
      if((this.cardsOnly||State.settings.companionMode)&&State.focusId===pet&&!State.pendingApproval)this.collapse();
    });
    this.desktop = new DesktopLink({
      openFromDesktop: (id, view, manual) => this.openFromDesktop(id, view, manual),
      showDiff: id=>{if(State.mode==='expanded'&&State.view==='overview'){const view=this.views.get('overview');view?.sync();view?.command?.('toggleDiff',id);}},
      reveal: () => this.reveal(),
      wardrobeFromDesktop: () => this.wardrobeFromDesktop(),
      dizzyFromDesktop: () => this.handleDizzy(),
    });
    this.build();
    const refreshEditing=()=>{
      const active=document.activeElement;
      const editing=State.mode==='expanded'&&document.hasFocus()&&!!active&&this.contentEl.contains(active)&&active.matches('input,textarea,[contenteditable="true"]');
      const before=this.fsm.editing;this.fsm.editing=editing;
      if(before&&!editing&&!this.wasInIsland)this.fsm.mouseLeft();
    };
    document.addEventListener('focusin',refreshEditing);
    document.addEventListener('focusout',()=>window.setTimeout(refreshEditing,0));
    window.addEventListener('focus',refreshEditing);
    window.addEventListener('blur',()=>window.setTimeout(refreshEditing,0));
    const cliRequests = new Set<string>();
    let wasPinned = false;
    if(this.cardsOnly)initializeRequestDestinations();
    void onEvent<import('../core/bridge').AgentRequest>("agent-request", ({ id, provider,origin,target,goalTarget }) => {
      if(goalTarget)return; // Background recipe decisions remain in the pet's chat; no selection effect.
      if(this.cardsOnly){
        const destination=requestDestinations.add({id,target});
        if(destination)void presentRequest(destination);
        else if(!target)void emitToWindow('pet-control','pet-control-request-error',{id,message:'O pedido não identifica uma conversa válida. Consulta as sessões ou o terminal de origem.'});
        return;
      }
      if(target?.origin==='external'){
        void emitToWindow('companions','companions-notice',{key:`external-request:${id}`,pet:target.petId,text:'Esta sessão de terminal precisa de uma decisão tua.',urgent:true,origin,view:'floating',session:{id:target.sessionId,backend:target.provider}});
        return;
      }
      if (!cliRequests.size) wasPinned = this.fsm.pinned;
      cliRequests.add(id);
      this.fsm.pinned = true;
      if (State.settings.companionMode) {
        void emitToWindow("companions", "companions-present", {id: taskPet(provider.toLowerCase())??({copilot:"agent_copilot"} as Record<string,string>)[provider.toLowerCase()],view:"prompt"});
      } else { this.reveal(); this.setView("prompt"); }
    });
    void onEvent<{ id: string }>("agent-request-ended", ({ id }) => {
      if(this.cardsOnly){requestDestinations.end(id);return;}
      cliRequests.delete(id);
      if (!cliRequests.size) this.fsm.pinned = wasPinned;
    });
    this.wireFsm();
    this.wireInput();
    window.addEventListener('resize',()=>{
      if(State.mode==='expanded'&&State.view==='overview'&&(this.cardsOnly||State.settings.companionMode))this.animateGeometry(false);
    });
    this.engine.onDizzy = () => this.handleDizzy();
    if (this.greeting) this.greeting.onComplete = () => {
      this.fsm.greetComplete();
      this.onGreetingDone?.();
    };
    State.subscribe(() => {
      this.dirty = true;
      this.ensureRunning();
    });
  }

  private get cardsOnly() { return this.presentation?.cardsOnly === true; }

  /** The request has its answer: the card goes and the session carries on. */
  private closeApproval() {
    const editor=State.endApproval();
    this.fsm.pinned = false;
    if(this.cardsOnly&&!editor){this.collapse();return;}
    if(editor&&State.settings.companionMode)this.alert(editor);
    else this.setView(editor??State.defaultView());
  }

  /**
   * Folds a card that is waiting for an answer down to the compact island,
   * without answering it (Mac #290). Nothing is decided: the request keeps
   * waiting, the island stays on screen, and opening it shows the card again.
   */
  foldApproval() {
    if (!State.pendingApproval || State.mode !== "expanded") return;
    State.isPinned = true;
    if (this.cardsOnly || State.settings.companionMode || this.desktop.centerSupported) { this.fsm.pinned = false; this.fsm.forceHidden(); return; }
    this.fsm.pinned = true;
    this.fsm.forcePetit();
  }

  // ── DOM ─────────────────────────────────────────────────────────────────────

  private build() {
    const actions: ViewActions = {
      setView: (v) => this.setView(v),
      cancelDrop: () => this.discardDrop(),
      collapse: () => this.collapse(),
      foldApproval: () => this.foldApproval(),
      setFocus: (id) => {
        State.setFocus(id);
        if (State.settings.companionMode) this.alert("overview");
        Sound.play("blip");
        // A pill with a waiting request opens on its card: going back to it
        // after looking at another pill brings the card up again.
        const req = State.pendingApproval;
        if (req?.pillId === id) this.setView(req.questions ? "question" : "approval");
      },
      openTerminal: () => {
        const task = State.focusTask;
        // Sessions from the Claude desktop app live there, not in a terminal.
        if (task?.id === CLAUDE_DESKTOP_ID) void Bridge.openClaudeDesktop();
        else if(task?.sessionId && task.sessionBackend){
          if(task.sessionOwned){this.setView('prompt');return;}
          void Bridge.petFocusSession(task.sessionBackend,task.sessionId).catch(()=>Bridge.petPanelOpen(360,50,task.id,'sessions'));
        }else void Bridge.openSession(task?.sessionId ?? null, task?.sessionCwd ?? null);
      },
      // The ↗ button — same targets as openAgentTarget() on macOS.
      openTarget: () => {
        const task = State.focusTask;
        if (!task) return;
        const urls: Record<string, string> = {
          integration_resend: "https://resend.com/emails",
          integration_vercel: "https://vercel.com/dashboard",
          integration_github: "https://github.com/pulls",
          integration_stripe: "https://dashboard.stripe.com/payments",
          integration_notion: "https://notion.so",
          integration_calcom: "https://app.cal.com/bookings",
        };
        if (task.id === CLAUDE_DESKTOP_ID) void Bridge.openClaudeDesktop();
        else if (task.id === "integration_claude" || task.sessionId) {
          if(task.sessionOwned)this.setView('prompt');
          else if(task.sessionId&&task.sessionBackend)void Bridge.petFocusSession(task.sessionBackend,task.sessionId).catch(()=>Bridge.petPanelOpen(360,50,task.id,'sessions'));
          else void Bridge.openSession(task.sessionId ?? null, task.sessionCwd ?? null);
        } else if (task.id === "integration_n8n") void Bridge.openN8n();
        // WhatsApp Desktop at the open conversation; WhatsApp Web when it isn't installed.
        else if (task.id === "integration_whatsapp") void Bridge.whatsappOpenApp();
        else if (task.id === "integration_gitea") void Bridge.openGitea();
        else if (task.id === SPOTIFY_ID) void Bridge.spotifyOpen();
        else if (urls[task.id]) void Bridge.openUrl(urls[task.id]);
      },
      openUrl: (url) => {
        if (url) void Bridge.openUrl(url);
      },
      decide: (d,context,interaction) => {
        void this.answerLegacy(context,()=>Bridge.approvalDecision(context.requestId,d),d,interaction);
      },
      answer: (answers,context) => {
        void this.answerLegacy(context,()=>Bridge.approvalAnswer(context.requestId,answers),'question');
      },
      answerInTerminal: (context) => {
        if(canAnswerApproval(context,State.pendingApproval,this.approvalVisible(context)))void this.handoffApproval(context);
      },
      toggleSound: () => {
        State.settings.soundEnabled = !State.settings.soundEnabled;
        Sound.setEnabled(State.settings.soundEnabled);
        void Bridge.saveSettings(State.settings).catch(Bridge.reportSettingsError);
        State.notify();
      },
      setVolume: (v) => {
        State.settings.soundVolume = v;
        Sound.setVolume(v);
        void Bridge.saveSettings(State.settings).catch(Bridge.reportSettingsError);
        State.notify();
      },
      setAutoClose: (s) => {
        State.settings.autoCloseInterval = s;
        this.fsm.homeToPetitDelay = s;
        void Bridge.saveSettings(State.settings).catch(Bridge.reportSettingsError);
        State.notify();
      },
      openSettingsWindow: () => void Bridge.openSettingsWindow(),
      blip: () => Sound.play("blip"),
      chooseOutfit: (selection) => {
        if (parseOutfit(State.settings.mochiOutfit) === selection) return;
        State.settings.mochiOutfit = selection;
        void Bridge.saveSettings(State.settings).catch(Bridge.reportSettingsError);
        Sound.play("pop");
        this.engine.triggerEmote("proud");
        State.notify();
      },
      previewOutfit: (outfit) => {
        State.wardrobePreview = outfit;
        State.notify();
      },
      keyboard: (on) => {
        // The chat and launch views manage the keyboard on their own.
        if (on) void Bridge.focusWindow(true);
        else if (!TYPING_VIEWS.has(State.view) && State.mode === "expanded") void Bridge.focusWindow(false);
      },
      launched: () => {
        Sound.play("send");
        this.engine.triggerEmote("happy");
        this.collapse();
      },
      holdOpen: (on) => {
        if (this.holdingOpen === on) return;
        this.holdingOpen = on;
        if (on) {
          this.fsm.pinned = true;
          this.fsm.cancelTimers();
        } else {
          this.fsm.pinned = State.isPinned || State.pendingApproval != null;
          if (!this.fsm.pinned && !this.wasInIsland && this.fsm.state === "home") this.fsm.mouseLeft();
        }
      },
    };

    if (!this.cardsOnly) this.wakeStrip = h("div", { id: "wake-strip" });
    this.closedDot = h("span", { class: "dot" });
    this.closedText = h("span", { class: "text" });
    this.closedEl = h("div", { id: "island-closed" }, this.closedDot, this.closedText);
    this.botGlow = h("div", { id: "bot-glow" });
    this.botCanvas = h("canvas", { id: "bot-canvas" });
    if (!this.cardsOnly) {
      this.greetingCanvas = h("canvas", { id: "greeting-canvas" });
      this.miniGrid = h("div", { id: "mini-grid" });
    }
    this.clockEl = h("div", { id: "island-clock" });
    this.countdown = h("div", { id: "countdown" });
    this.compactPlanDot = h("i", { class: "compact-plan-dot" });
    this.compactPlanLabel = h("span", { class: "compact-plan-label" });
    this.compactPlan = h(
      "button",
      {
        id: "compact-plan",
        title: tl("Claude plan usage"),
        onmousedown: (e) => {
          e.stopPropagation();
        },
        onclick: (e) => {
          e.stopPropagation();
          const me = e as MouseEvent;
          if (me.button === 0) this.openClaudePlan();
        },
      },
      this.compactPlanDot,
      this.compactPlanLabel,
    );

    this.header = this.cardsOnly ? buildPetCardHeader(actions) : buildHeader(actions);
    this.views = buildViews(actions, () => this.animateGeometry(false), {cardsOnly: this.cardsOnly});
    this.viewsEl = h("div", { id: "views" });
    for (const v of this.views.values()) this.viewsEl.append(v.el);
    this.contentEl = h("div", { id: "content" }, this.header.el, this.viewsEl);

    // The drop sequence draws the card, the bar and its own Mochi. It sits under
    // the header, which stays visible on top of it exactly as on macOS.
    this.uploadCanvas = new UploadCanvas({
      ask: () => {
        State.promptContext = State.droppedFile
          ? { kind: "file", name: State.droppedFile.name, path: State.droppedFile.path }
          : null;
        this.setView("prompt");
      },
      cancel: () => this.discardDrop(),
    });

    this.clipEl = h(
      "div",
      { id: "island-clip" },
      ...(this.greetingCanvas ? [this.greetingCanvas] : []),
      this.uploadCanvas.el,
      this.contentEl,
    );
    this.islandEl = h(
      "div",
      { id: "island" },
      this.clipEl,
      this.botGlow,
      this.botCanvas,
      ...(this.miniGrid ? [this.miniGrid] : []),
      this.compactPlan,
      this.clockEl,
      this.closedEl,
      this.countdown,
    );

    const dpr = Math.min(2, window.devicePixelRatio || 1);
    if (this.greetingCanvas) {
      this.greetingCanvas.width = Math.round(EXPANDED_W * dpr);
      this.greetingCanvas.height = Math.round(150 * dpr);
      this.greetingCanvas.style.width = `${EXPANDED_W}px`;
      this.greetingCanvas.style.height = "150px";
    }

    if (this.wakeStrip) this.root.append(this.wakeStrip);
    this.root.append(this.islandEl);
    if (this.cardsOnly) this.root.classList.add('pet-cards-runtime');
    this.applyGeometry();
  }

  // ── FSM ─────────────────────────────────────────────────────────────────────

  private wireFsm() {
    this.fsm.homeToPetitDelay = State.settings.autoCloseInterval;
    if (this.cardsOnly) {
      // A contextual card has only open and closed states. No compact surface,
      // greeting, hover wake or fallback presentation is installed in this entry.
      this.fsm.openOnHover = false;
      this.fsm.petitToHiddenDelay = 0;
      this.fsm.onTransition = (_from, to) => {
        if (to === 'home') {
          this.expand(State.defaultView());
          if (!this.wasInIsland&&!(this.fsm instanceof CardLifecycle&&this.fsm.manual)) this.fsm.mouseLeft();
        } else if (to === 'hidden') this.setMode('hidden');
        else this.fsm.forceHidden();
      };
      return;
    }
    this.fsm.petitToHiddenDelay = State.settings.companionMode ? 2 : 60;
    this.fsm.openOnHover = State.settings.openOnHover;
    this.fsm.onTransition = (from, to) => {
      // The greeting is over, however it ended: back to his desktop spot.
      if (from === "coucou" && to !== "coucou") this.desktop.launch();
      switch (to) {
        case "hidden":
          this.setMode("hidden");
          break;
        case "petit":
          if (this.desktop.centerSupported || (State.settings.companionMode && this.desktop.supported)) {
            this.fsm.forceHidden();
            return;
          }
          if (from === "coucou") this.greeting?.interrupt();
          else if (from === "hidden" && !this.silentReveal) Sound.play("peek");
          this.setMode("compact");
          if (from === "coucou") State.view = State.defaultView();
          if (!this.wasInIsland&&!(this.fsm instanceof CardLifecycle&&this.fsm.manual)) this.fsm.mouseLeft();
          break;
        case "home":
          this.expand(this.openingView());
          if (!this.wasInIsland&&!(this.fsm instanceof CardLifecycle&&this.fsm.manual)) this.fsm.mouseLeft();
          // Hooks may have been installed in a terminal since: the idle cards
          // say so on the next open, without polling while the island is shut.
          void refreshHookPills();
          break;
        case "coucou":
          this.expand("greeting");
          this.greeting?.start();
          break;
      }
      State.notify();
      if (from === "hidden") this.onWake?.();
    };
  }

  launch() {
    if (this.cardsOnly) {
      void this.desktop.launch();
      if (State.mode !== 'expanded') {
        this.collapsed = true;
        void Bridge.setCollapsed(true);
      }
      return;
    }
    if (this.desktop.centerSupported || (State.settings.companionMode && this.desktop.supported)) {
      // The shared centre owns the top edge even when desktop pets are off.
      // Keep explicit document/approval cards available without waking a pet.
      this.desktop.launch();
      this.fsm.forceHidden();
      this.collapsed = true;
      void Bridge.setCollapsed(true);
    } else {
      this.fsm.launch();
    }
  }

  openFromDesktop(id?: string, view?: string, manual=false) {
    if (id) State.setFocus(id);
    // A companion's completed ingestion enters the real document actions.
    // The hover canvas belongs only to the still-active native drag.
    if(view==='choose'){
      UploadSeq.deactivate();this.dragHeight=null;this.dragOwner=null;State.fileDragOver=false;
      this.engine.animateMorph(0);
    }
    void Bridge.reposition();
    const request = State.pendingApproval;
    const decision=request?.pillId===State.focusId&&(!view||['overview','approval','question'].includes(view));
    const target = decision?(request.questions?'question':'approval'):view && view in VIEW_LAYOUTS ? view as IslandViewName : id && request?.pillId !== id ? "overview" : State.defaultView();
    this.manualOpening=manual;
    try{this.alert(target, true);}finally{this.manualOpening=false;}
  }

  // ── Mode / view ─────────────────────────────────────────────────────────────

  private setMode(mode: IslandMode) {
    const prev = State.mode;
    if (mode === prev) return;
    State.mode = mode;
    if (mode === "expanded") Sound.play("open");
    if (prev === "expanded") {
      Sound.play("close");
      // A folded card is still waiting: it keeps the island pinned.
      if (!State.pendingApproval) State.isPinned = false;
      void Bridge.focusWindow(false);
      // Another pill's alert borrowed the front: the pill you had comes back (Mac).
      restoreAlertFocus();
    }
    if (mode !== "expanded") {
      closePlanCard();
      this.engine.resetMorph();
      // Nothing can be seen of the sequence once the island is shut, and leaving
      // it running would keep the frame loop awake — the island must cost
      // nothing while hidden.
      UploadSeq.deactivate();
    }
    // Folding all the way: the closed island's width for what it will show.
    if (mode === "hidden") this.updateClosed();
    else this.closedEl.classList.remove("on");
    this.scheduleClosedLife();
    this.updateWindowCollapsed();
    this.animateGeometry(modeOrder(mode) < modeOrder(prev));
    State.notify();
  }

  /** True while the drop sequence owns the island body. */
  private get uploadActive(): boolean {
    return State.mode === "expanded" && UploadSeq.isActive && UPLOAD_VIEWS.has(State.view);
  }

  /** Navigating out of the drop flow ends the sequence, as on macOS. */
  private stopSequenceIfLeaving(view: IslandViewName) {
    if (UploadSeq.isActive && !UPLOAD_VIEWS.has(view)) UploadSeq.deactivate();
    if(!UPLOAD_VIEWS.has(view)){this.dragHeight=null;this.dragOwner=null;State.fileDragOver=false;}
  }

  /** Click on compact plan gauge: opens the Claude plan card on the overview. */
  openClaudePlan() {
    Sound.resume();
    State.lastActivity = performance.now();
    this.fsm.userInteracted();
    State.planDetailIsCodex = false;
    State.showingPlanDetail = true;
    this.fsm.forceHome();
    this.expand("overview");
    State.notify();
  }

  expand(view: IslandViewName) {
    if (this.cardsOnly && view === 'settings') { void Bridge.openSettingsWindow(); return; }
    if (view === "prompt" && (State.settings.companionMode || this.cardsOnly) && !providerForPill(State.focusId ?? undefined)) view = "overview";
    this.stopSequenceIfLeaving(view);
    if (view !== "overview") closePlanCard();
    State.view = view;
    if (State.mode !== "expanded") this.setMode("expanded");
    else this.animateGeometry(false);
    this.views?.get(view)?.sync();
    State.lastActivity = performance.now();
    State.notify();
  }

  setView(view: IslandViewName) {
    if((view==='approval'||view==='question')&&State.pendingApproval?.pillId===State.focusId){void this.presentApproval(approvalContext(State.pendingApproval,view));return;}
    this.approvalEpoch++;
    if (this.cardsOnly && view === 'settings') { void Bridge.openSettingsWindow(); return; }
    if (view === "prompt" && (State.settings.companionMode || this.cardsOnly) && !providerForPill(State.focusId ?? undefined)) view = "overview";
    this.stopSequenceIfLeaving(view);
    if (view !== "overview") closePlanCard();
    if (State.mode !== "expanded") {
      this.fsm.forceHome();
      State.view = view;
      this.views?.get(view)?.sync();
      this.animateGeometry(false);
      State.notify();
      return;
    }
    const grew = VIEW_LAYOUTS[view].height >= VIEW_LAYOUTS[State.view].height;
    State.view = view;
    this.views?.get(view)?.sync();
    State.lastActivity = performance.now();
    this.animateGeometry(!grew);
    State.notify();
  }

  collapse() {
    this.approvalEpoch++;
    if (this.cardsOnly || State.settings.companionMode || this.desktop.centerSupported) { this.fsm.pinned = false; this.fsm.forceHidden(); return; }
    // A waiting card is only ever folded, never dropped by a close.
    if (State.pendingApproval) {
      this.foldApproval();
      return;
    }
    State.isPinned = false;
    this.fsm.pinned = false;
    // Drive the state machine rather than the mode: setting the mode behind its
    // back left it thinking the island was still open, and a click on the compact
    // island then did nothing — the island could never be reopened.
    this.fsm.forcePetit();
  }

  /** Alert from the hook server: open on this view. Pinned alerts never auto-close. */
  alert(view: IslandViewName, anchored = false) {
    if (this.cardsOnly && view === 'settings') { void Bridge.openSettingsWindow(); return; }
    if((view==='approval'||view==='question')&&State.pendingApproval?.pillId===State.focusId){
      void this.presentApproval(approvalContext(State.pendingApproval,view));return;
    }
    this.approvalEpoch++;
    if (this.desktop.companionsActive && !anchored) {
      void emitToWindow("companions", "companions-present", { id: State.focusId, view });
      return;
    }
    this.renderAlert(view);
  }

  private renderAlert(view:IslandViewName){
    if(this.fsm instanceof CardLifecycle)this.fsm.setManual(this.manualOpening,this.cardPetPointer.get(State.focusId??'')?.inside??false,this.wasInIsland||this.pointerInside===true);
    this.fsm.pinned = State.isPinned;
    this.fsm.forceHome();
    this.expand(view);
    if(this.fsm instanceof CardLifecycle&&this.fsm.manual&&this.cardPetPointer.get(State.focusId??'')?.inside===false&&!this.wasInIsland&&this.pointerInside!==true)this.fsm.mouseLeft();
    // forceHome also cancels timers when another card is already open. In
    // that case there is no FSM transition to restart the leave countdown.
    if (!this.wasInIsland&&!(this.fsm instanceof CardLifecycle&&this.fsm.manual)) this.fsm.mouseLeft();
  }

  private approvalVisible(context:ApprovalContext):boolean{
    if(document.hidden||!sameApproval(context,State.pendingApproval)||State.mode!=='expanded'||State.view!==context.view||State.focusId!==context.petId)return false;
    const view=this.views.get(context.view)?.el;
    if(!view?.isConnected||!view.classList.contains('on'))return false;
    if (Number(getComputedStyle(this.contentEl).opacity) < 1 || Number(getComputedStyle(view).opacity) < 1) return false;
    const clip=this.islandEl.getBoundingClientRect();
    const controls=Array.from(view.querySelectorAll<HTMLElement>('.actions button'));
    const description=view.querySelector<HTMLElement>('.code,.question-text');
    if(!description||!controls.length)return false;
    return [description,...controls].every(node=>{
      const r=node.getBoundingClientRect(),style=getComputedStyle(node);
      return style.display!=='none'&&style.visibility!=='hidden'&&Number(style.opacity)>.05&&r.width>0&&r.height>0&&r.left>=Math.max(0,clip.left)-1&&r.right<=Math.min(innerWidth,clip.right)+1&&r.top>=Math.max(0,clip.top)-1&&r.bottom<=Math.min(innerHeight,clip.bottom)+1;
    });
  }

  presentApproval(context:ApprovalContext):Promise<boolean>{
    const opening=this.approvalOpening;
    if(opening&&opening.generation===this.approvalEpoch&&opening.context.requestId===context.requestId&&opening.context.sessionId===context.sessionId&&opening.context.petId===context.petId&&opening.context.view===context.view)return opening.promise;
    if(canAnswerApproval(context,State.pendingApproval,this.approvalVisible(context)))return Promise.resolve(true);
    if(sameApproval(context,State.pendingApproval))State.pendingApproval!.presentationReady=false;
    const record={context,generation:++this.approvalEpoch,promise:Promise.resolve(false)};
    this.approvalOpening=record;
    this.approvalLatest={context,generation:record.generation};
    const current=(scope:ApprovalContext)=>this.approvalEpoch===record.generation&&sameApproval(scope,State.pendingApproval);
    const visible=(scope:ApprovalContext)=>current(scope)&&this.approvalVisible(scope);
    const paint=()=>Promise.race([new Promise<void>(resolve=>requestAnimationFrame(()=>resolve())),new Promise<void>(resolve=>window.setTimeout(resolve,40))]);
    record.promise=Promise.resolve().then(()=>presentApproval(context,{
      current,visible,
      prepare:async scope=>{
        if(!current(scope))return false;
        this.renderAlert(scope.view);
        if(!current(scope)||State.mode!=='expanded'||State.view!==scope.view)return false;
        // A fresh layer surface can throttle animation frames until it has drawn.
        // Measure the complete decision card before preparing its native input region.
        const { w, h, r } = this.targetSize();
        this.width.jump(w);
        this.height.jump(h);
        this.radius.jump(r);
        this.applyGeometry();
        this.syncDom();
        const until=performance.now()+450;
        while(!visible(scope)&&performance.now()<until){
          if(!current(scope)||State.mode!=='expanded'||State.view!==scope.view)return false;
          this.frames.wake();await paint();
        }
        if(!visible(scope))return false;
        if(await Bridge.prepareApprovalSurface(this.islandRect(),()=>visible(scope))!==true)return false;
        if(!visible(scope))return false;
        await paint();return visible(scope);
      },
      acknowledge:scope=>Bridge.approvalPresented(scope),
      ready:scope=>{if(current(scope)){State.pendingApproval!.presentationReady=true;State.notify();}},
      handoff:scope=>{
        const newer=this.approvalLatest;
        if(newer&&newer.generation>record.generation&&newer.context.requestId===scope.requestId&&newer.context.sessionId===scope.sessionId&&newer.context.petId===scope.petId)return;
        return this.handoffApproval(scope);
      },
    })).finally(()=>{if(this.approvalOpening===record)this.approvalOpening=null;});
    return record.promise;
  }

  private async handoffApproval(context:ApprovalContext){
    const request=sameApproval(context,State.pendingApproval)?State.pendingApproval:null;
    if(request?.answering)return;
    if(request){request.answering=true;request.feedback='';State.notify();}
    try{await Bridge.approvalHandoff(context.requestId);}
    catch(error){
      if(request&&sameApproval(context,State.pendingApproval)){
        request.answering=false;request.feedback=`Não foi possível confirmar a entrega ao terminal: ${String(error).replace(/^Error:\s*/,'')}`;State.notify();
      }
      return;
    }
    handoffPendingApproval(this,{requestId:context.requestId,sessionId:context.sessionId,reason:'presentation-unavailable'});
  }

  private async answerLegacy(context:ApprovalContext,send:()=>Promise<boolean>,kind:'allow'|'deny'|'question',interaction?:{trusted:boolean;detail:number}){
    const req=State.pendingApproval;
    if(!req||req.answering||!canAnswerApproval(context,req,this.approvalVisible(context)))return;
    req.answering=true;req.feedback='';State.notify();
    void Bridge.log(`decide ${kind} req=${context.requestId} trusted=${interaction?.trusted??false} detail=${interaction?.detail??0}`);
    try{
      const accepted=await send();if(!sameApproval(context,State.pendingApproval))return;
      if(accepted===true){Sound.play(kind==='deny'?'blip':'approve');this.closeApproval();}
      else req.feedback='Não foi possível confirmar esta resposta. O pedido mantém-se por resolver.';
    }catch(error){if(sameApproval(context,State.pendingApproval))req.feedback=String(error).replace(/^Error:\s*/,'');}
    finally{if(sameApproval(context,State.pendingApproval)){req.answering=false;State.notify();}}
  }

  /** A new Coucou waits and Mochi has nothing else to say (he is blue). */
  private updateHintOn(): boolean {
    return !State.paused && showsUpdateHint(Updates.waiting(), State.effectiveState, State.pendingApproval != null);
  }

  /**
   * What a click or a hover opens on: while Mochi is blue, the new version
   * ("Coucou X is out", Update now); otherwise the usual view. A waiting
   * permission or question always comes first.
   */
  private openingView(): IslandViewName {
    return this.updateHintOn() ? "update" : State.defaultView();
  }

  reveal() {
    if (this.cardsOnly || State.settings.companionMode || this.desktop.centerSupported) return;
    this.fsm.reveal();
  }

  /** Music started playing: the compact island, without the peek sound (musicReveal). */
  revealSilently() {
    if (this.cardsOnly || State.settings.companionMode || this.desktop.centerSupported) return;
    this.silentReveal = true;
    this.fsm.reveal();
    this.silentReveal = false;
  }

  /** Right-click on Mochi: wardrobe open ↔ back to the usual view. */
  toggleWardrobe() {
    if (State.paused || State.mode === "hidden") return;
    // The greeting and the drop sequence draw a Mochi of their own.
    if (State.mode === "expanded" && (State.view === "greeting" || this.uploadActive)) return;
    if (State.mode === "expanded" && State.view === "wardrobe") this.setView(State.defaultView());
    else this.setView("wardrobe");
  }

  /**
   * Right-click on the desktop Mochi (macOS openWardrobeFromDesktop): opens the
   * wardrobe from any state, or goes back if it is already open.
   */
  wardrobeFromDesktop() {
    this.wardrobeAnywhere();
  }

  /**
   * The wardrobe from any state — compact or hidden island included — or back
   * to the usual view if it is already open. The desktop Mochi's right-click
   * and the wardrobe shortcut (`open-wardrobe`) both land here.
   */
  wardrobeAnywhere() {
    if (State.mode === "expanded" && State.view === "wardrobe") {
      this.setView(State.defaultView());
      return;
    }
    if (State.paused) return;
    this.alert("wardrobe");
  }

  /** An alert stopped waiting for an answer: let the island auto-close again. */
  dropPin() {
    this.fsm.pinned = false;
    // The countdown the pin held back starts now, if the mouse is elsewhere.
    if (!this.wasInIsland&&!(this.fsm instanceof CardLifecycle&&this.fsm.manual)) this.fsm.mouseLeft();
  }

  // ── Keyboard shortcuts (island/shortcuts.ts) ────────────────────────────────

  emote(name: BotEmoteName) {
    this.engine.triggerEmote(name);
    this.ensureRunning();
  }

  /** Ctrl+P: keep the open island from folding away, or let it fold again. */
  setPinned(on: boolean) {
    State.isPinned = on;
    this.fsm.pinned = on;
    if (on) {
      // The countdown bar reads the state machine's deadline, cleared with it.
      this.fsm.cancelTimers();
    } else if (!this.wasInIsland && this.fsm.state === "home") {
      this.fsm.mouseLeft();
    }
    State.notify();
  }

  /** The island takes the keyboard, so its own shortcuts work (Mac: makeKey).
   *  It gives it back when it closes, or when the chat is left. */
  takeKeyboard() {
    void Bridge.focusWindow(true);
  }

  /** The desktop shortcut needs a desktop Mochi: none on GNOME's Wayland. */
  canLeaveIsland(): boolean {
    return this.desktop.supported;
  }

  /** The desktop shortcut (macOS DesktopMochiController.flyOutOrHome). */
  flyOutOrHome() {
    // The greeting and the drop sequence draw a Mochi of their own: he stays
    // for them, as he does for a drag (canDragOut).
    const busy = State.mode === "expanded" && (State.view === "greeting" || this.uploadActive);
    if (busy && !State.mochiOnDesktop) return;
    this.desktop.flyOutOrHome();
  }

  /** Ctrl+O / Ctrl+E go to the view on screen. */
  viewCommand(command: ViewCommand) {
    this.views.get(State.view)?.command?.(command);
  }

  // ── File drop ───────────────────────────────────────────────────────────────

  private onDragDrop(e: { type: string; paths?: string[];dropId?:string;error?:string }) {
    if (e.type !== "over") void Bridge.log(`drag ${e.type} ${e.paths?.length ?? 0} file(s)`);
    if (State.paused) return;
    if(e.type==='rejected'){
      const owner=this.dragOwner,provider=owner?.provider??State.chatProvider;
      this.dragOwner=null;this.dragHeight=null;State.fileDragOver=false;
      UploadSeq.deactivate();this.engine.animateMorph(0);
      State.chatFeedback.set(provider,e.error??'O documento não foi recebido. Volta a arrastá-lo para o pet.');
      if(provider===State.chatProvider&&State.view==='upload'&&State.pendingApproval?.pillId!==State.focusId)this.setView(State.fileFor(provider)?'choose':'prompt');
      else this.animateGeometry(true);
      State.notify();return;
    }
    switch (e.type) {
      case "enter":
      case "over": {
        if(State.pendingApproval?.pillId===State.focusId)return;
        if (State.fileDragOver) return;
        this.dragHeight=this.targetSize().h;
        this.dragOwner={provider:State.chatProvider,conversationId:dialogueId(State.chatProvider),pet:State.focusId};
        State.fileDragOver = true;
        this.engine.animateMorph(1);
        // enterZone must run before the island expands, so the sequence is
        // already active by the time the view becomes `upload`.
        UploadSeq.enterZone(State.mouseInIsland.x, State.mouseInIsland.y);
        // This surface already owns the drag. Re-presenting it through the
        // habitat moves the native destination out from under the pointer.
        this.manualOpening=this.cardsOnly;
        try{this.alert("upload",true);}finally{this.manualOpening=false;}
        break;
      }
      case "leave": {
        if (!State.fileDragOver) return;
        State.fileDragOver = false;
        this.engine.animateMorph(0);
        UploadSeq.exitZone();
        State.notify();
        // A same-turn enter/drop can take the hold before the manual close runs.
        if(this.fsm instanceof CardLifecycle)this.fsm.refreshHold();
        break;
      }
      case "drop": {
        State.fileDragOver = false;
        const owner=this.dragOwner;this.dragOwner=null;this.dragHeight=null;
        const paths = e.paths??[];
        if (!paths.length) {
          this.engine.animateMorph(0);
          this.setView(State.defaultView());
          return;
        }
        void this.swallow(paths,e.dropId,owner);
        break;
      }
    }
  }

  /**
   * Mochi eats the file. Nothing here waits on the file system: the copy into
   * the inbox runs in the background and swaps the path in when it lands, so a
   * slow disk can never stall the animation — same as FileDropHandler on macOS.
   */
  private dropSequence=0;
  private providerDrops=new Map<string,number>();
  private providerDropTokens=new Map<string,string>();
  private async swallow(_paths: string[],dropId?:string,owner:{provider:string;conversationId:string|undefined;pet:string|null}|null=null) {
    const sequence=++this.dropSequence,provider=owner?.provider??State.chatProvider;
    this.cardIngesting++;
    this.providerDrops.set(provider,sequence);
    if(dropId)this.providerDropTokens.set(provider,dropId);
    try {
      const batch=await receiveDocumentDrop(Bridge,provider,dropId,owner?owner.conversationId:dialogueId(provider));
      const cid=batch.attachments[0]?.conversationId??owner?.conversationId??dialogueId(provider);
      const refreshed=await refreshDocumentState(provider,cid);
      State.chatFeedback.set(provider,documentBatchMessage(batch));State.notify();
      if(!batch.attachments.length)throw Error(documentBatchMessage(batch));
      if(sequence===this.dropSequence)UploadSeq.deactivate();
      if(!refreshed.applied){if(sequence===this.dropSequence&&provider===State.chatProvider&&State.view==='upload'&&State.pendingApproval?.pillId!==State.focusId){this.engine.animateMorph(0);this.setView(State.fileFor(provider)?'choose':'prompt');}return;}
      // The file is ready. Retire the pre-drop canvas so it cannot cover the
      // real document actions while still waiting for performDrop().
      if(sequence===this.dropSequence)UploadSeq.deactivate();
      if(sequence!==this.dropSequence || provider!==State.chatProvider || State.pendingApproval?.pillId===State.focusId)return;
      this.engine.gulp();Sound.play("approve");this.engine.triggerEmote("happy");this.engine.animateMorph(0);
      this.setView("choose");
    } catch(error) {
      if(this.providerDrops.get(provider)!==sequence)return;
      const message=String(error).replace(/^Error:\s*/, "");
      State.chatFeedback.set(provider,message);State.notify();
      const pet=owner?.pet??State.focusId;
      if(pet && State.settings.companionMode)void emitToWindow("companions","companions-notice",{key:`file:${sequence}`,pet,text:message,urgent:false,view:"prompt"});
      if(sequence!==this.dropSequence || provider!==State.chatProvider || State.pendingApproval?.pillId===State.focusId)return;
      UploadSeq.deactivate();this.engine.animateMorph(0);this.setView("prompt");Sound.play("error");
    } finally {this.cardIngesting--;if(this.fsm instanceof CardLifecycle)this.fsm.refreshHold();}
  }

  /** "Cancel" on the dropped file: forget it, so the chat does not pick it up. */
  private discardDrop() {
    this.dropSequence++;
    this.providerDrops.delete(State.chatProvider);
    const provider=State.chatProvider,dropId=this.providerDropTokens.get(provider),file=State.fileFor(provider),uploading=State.view==='upload';
    this.providerDropTokens.delete(provider);
    const action=uploading&&dropId?Bridge.petDocumentCancelDrop(provider,dropId):file?.id&&file.conversationId?Bridge.petDocumentRemove(provider,file.conversationId,file.id):null;
    if(action)void action.then(()=>refreshDocumentState(provider)).catch(error=>{State.chatFeedback.set(provider,String(error).replace(/^Error:\s*/,''));State.notify();});
    this.setView(State.defaultView());
  }

  /**
   * Sounds and view changes hung off the canvas timeline: a `tick` every 10 %,
   * the ✓ chime when the bar completes, then `choose` once Mochi has grown back.
   */
  private stepSequence() {
    const since = UploadSeq.sinceDrop();
    if (since == null) return;
    const dur = State.uploadDuration;
    const p = Math.max(0, Math.min(1, (since - PRE_PROGRESS) / dur));

    // The bar and the percentage follow the same eased curve as Mochi.
    State.uploadProgress = uploadProgressCurve(p);
    if (State.view === "uploading") this.views.get("uploading")?.sync();

    const tens = Math.floor(p * 10);
    if (tens > this.uploadTens && tens < 10) {
      this.uploadTens = tens;
      Sound.play("tick");
    }

    if (!this.uploadDone && since >= PRE_PROGRESS + dur) {
      this.uploadDone = true;
      Sound.play("approve");
      this.engine.triggerEmote("happy");
    }
    // The extra second is the grow-back, after which the choose card is up.
    if (since >= PRE_PROGRESS + dur + 1 && State.view === "uploading") {
      this.setView("choose");
    }
  }

  // ── Geometry ────────────────────────────────────────────────────────────────

  /** The closed island stays on screen (anything but "hidden"). */
  private get closedShows(): boolean {
    return !this.cardsOnly && closedIsland(State.settings.closedIsland) !== "hidden";
  }

  private targetSize(): { w: number; h: number; r: number } {
    if (State.mode === "hidden" && this.closedShows) {
      return { w: this.closedW, h: CLOSED_H, r: 10 };
    }
    let { w, h } = islandSize(State.mode, State.view, State.chatHistory.length);
    if (State.mode === "expanded" && State.view === "overview") {
      if (State.settings.companionMode || this.cardsOnly) {
        const viewport=Number.isFinite(window.innerHeight)&&window.innerHeight>0?window.innerHeight:PANEL_H;
        w = 640; h = Math.min(520,Math.max(1,viewport-24));
      }
      if (State.focusId === "integration_spotify") {const viewport=Number.isFinite(window.innerHeight)&&window.innerHeight>0?window.innerHeight:560;h=Math.min(520,Math.max(1,viewport-24));}
    }
    if (State.mode === "expanded" && State.view === "question" && State.pendingApproval?.questions) {
      h = QUESTION_PICKER_H;
    }
    if (this.cardsOnly && State.mode === 'expanded' && State.view === 'mail') h = 320;
    if(this.cardsOnly&&State.mode==='expanded'&&State.view==='prompt'){
      const viewport=Number.isFinite(window.innerHeight)&&window.innerHeight>0?window.innerHeight:PANEL_H;
      h=Math.min(Math.max(1,viewport-24),Math.max(h,320));
    }
    if(State.mode==='expanded'&&State.view==='prompt'&&this.views.get('prompt')?.el.querySelector('.task-notice:not([hidden])'))h=Math.max(h,316);
    if(State.mode==='expanded'&&State.view==='upload'&&this.dragHeight!==null)h=Math.max(h,this.dragHeight);
    const r = State.mode === "expanded" ? EXPANDED_CORNER : ROUNDED_CORNER;
    return { w, h, r };
  }

  private animateGeometry(shrinking: boolean) {
    const { w, h, r } = this.targetSize();
    if (shrinking) {
      this.width.curveTowards(w);
      this.height.curveTowards(h);
      this.radius.curveTowards(r);
    } else {
      this.width.springTo(w);
      this.height.springTo(h);
      this.radius.springTo(r);
    }
    this.ensureRunning();
  }

  private applyGeometry() {
    const w = this.width.value;
    const hh = this.height.value;
    const r = this.radius.value;
    this.islandEl.classList.toggle("companion-card", State.settings.companionMode || this.cardsOnly);
    this.islandEl.classList.toggle('companion-overview',(State.settings.companionMode || this.cardsOnly)&&State.view==='overview');
    this.islandEl.classList.toggle("decision-surface", State.mode === "expanded" &&
      (State.view === "approval" || State.view === "question"));
    this.islandEl.style.width = `${w}px`;
    this.islandEl.style.height = `${hh}px`;
    this.islandEl.style.borderRadius = State.settings.companionMode || this.cardsOnly ? `${r}px` : `0 0 ${r}px ${r}px`;
    this.islandEl.style.transform = `translateX(-50%)`;
    // These follow the island as it resizes, so they belong here rather than in
    // the state-driven DOM sync.
    if (this.miniGrid) {
      this.miniGrid.style.left = `${w - 40 - 22.5}px`;
      this.miniGrid.style.top = `${hh / 2 - 14.5}px`;
    }
    if (this.greetingCanvas) this.greetingCanvas.style.left = `${(w - EXPANDED_W) / 2}px`;
    this.clockEl.style.height = `${hh}px`;
    this.uploadCanvas.el.style.left = `${(w - EXPANDED_W) / 2}px`;

    const viewportW = window.innerWidth > 0 ? window.innerWidth : PANEL_W;
    const rect = { x: (viewportW - w) / 2, y: 0, w, h: hh };
    const p = this.pushedRect;
    if (Math.abs(p.x - rect.x) > 0.5 || Math.abs(p.w - rect.w) > 0.5 || Math.abs(p.h - rect.h) > 0.5) {
      this.pushedRect = rect;
      void Bridge.setIslandRect(rect.x, rect.y, rect.w, rect.h);
    }
  }

  /** Island rect in window coordinates (origin top-left of the 720×320 window). */
  private islandRect(): { x: number; y: number; w: number; h: number } {
    const w = this.width.value;
    const hh = this.height.value;
    const viewportW = window.innerWidth > 0 ? window.innerWidth : PANEL_W;
    return { x: (viewportW - w) / 2, y: 0, w, h: hh };
  }

  // ── Window collapse (hidden → tiny wake strip, zero polling) ────────────────

  private updateWindowCollapsed() {
    if (State.mode === "hidden") {
      // State notifications must not keep postponing the same hide operation.
      if (this.collapsed || this.collapseTimer != null) return;
      this.collapseTimer = window.setTimeout(() => {
        this.collapseTimer = null;
        if (State.mode !== "hidden") return;
        this.collapsed = true;
        this.sendCollapsedSize(true);
      }, 420);
      return;
    }
    if (this.collapseTimer != null) {
      window.clearTimeout(this.collapseTimer);
      this.collapseTimer = null;
    }
    if (this.collapsed) {
      this.collapsed = false;
      this.collapsedTo = { w: 0, h: 0 };
      void Bridge.setCollapsed(false);
    }
  }

  /**
   * Mochi in the closed island now and then blinks or glances around, as he
   * does on a Mac without a notch: a few frames every few seconds, the loop
   * asleep in between. Nothing runs for the other closed islands.
   */
  private scheduleClosedLife() {
    if (this.closedLife != null) window.clearTimeout(this.closedLife);
    this.closedLife = null;
    if (!this.closedShows || State.mode !== "hidden" || closedIsland(State.settings.closedIsland) !== "mochi") {
      this.closedLook = { x: 0, y: 0 };
      return;
    }
    this.closedLife = window.setTimeout(() => {
      this.closedLife = null;
      if (State.mode !== "hidden" || State.paused) return this.scheduleClosedLife();
      if (Math.random() < 0.55) {
        this.engine.blink();
      } else {
        this.closedLook = { x: (Math.random() * 2 - 1) * 0.8, y: (Math.random() * 2 - 1) * 0.3 };
      }
      this.closedAwakeUntil = performance.now() + 700;
      this.ensureRunning();
      this.scheduleClosedLife();
    }, 2500 + Math.random() * 3500);
  }

  /** The pointer is on the folded window (Rust's `closed-hover`): the island wakes. */
  wakeFromClosed() {
    if (this.cardsOnly || State.mode !== "hidden") return;
    Sound.resume();
    this.fsm.mouseEntered();
  }

  /** Tells Rust the folded window's size: the closed island's, or none (the strip). */
  private sendCollapsedSize(force = false) {
    const size = this.closedShows ? { w: this.closedW, h: CLOSED_H } : { w: 0, h: 0 };
    if (!force && size.w === this.collapsedTo.w && size.h === this.collapsedTo.h) return;
    this.collapsedTo = size;
    if (size.w > 0) void Bridge.setCollapsed(true, size.w, size.h);
    else void Bridge.setCollapsed(true);
  }

  /**
   * What the closed island shows, redrawn when it changes (the minute, the
   * song, the plan): a new width animates the island and, once folded,
   * resizes the window to it.
   */
  private updateClosed() {
    const style = closedIsland(State.settings.closedIsland);
    const track = Spotify.state.track;
    const content: ClosedContent | null = State.mode === "hidden" || this.collapsed
      ? closedContent(style, {
        now: new Date(),
        locale: language(),
        planUsage: State.planUsage,
        music: State.spotifyPlaying && track ? { title: track.title, artist: track.artist } : null,
      })
      : null;
    const key = content ? `${style}|${content.text}|${content.dot ?? ""}|${content.note}` : style;
    const shown = State.mode === "hidden" && this.closedShows;
    this.closedEl.classList.toggle("on", shown && content != null);
    if (key === this.closedKey) return;
    this.closedKey = key;
    this.closedText.textContent = content?.text ?? "";
    this.closedEl.classList.toggle("note", content?.note === true);
    this.closedDot.style.display = content?.dot ? "" : "none";
    if (content?.dot) this.closedDot.style.background = content.dot;
    // Measured as drawn: the font and the language decide the width.
    const extras = (content?.dot ? 12 : 0) + (content?.note ? 16 : 0);
    const w = closedWidth(content ? this.closedText.scrollWidth : 0, extras);
    if (w !== this.closedW) {
      this.closedW = w;
      if (State.mode === "hidden") {
        this.animateGeometry(w < this.width.value);
        if (this.collapsed) this.sendCollapsedSize();
      }
    }
  }

  // ── Input ───────────────────────────────────────────────────────────────────

  private wireInput() {
    if (this.cardsOnly) { this.wireCardInput(); return; }
    const wake = () => {
      if (this.desktop.companionsActive || this.desktop.centerSupported) return;
      Sound.resume();
      if (State.mode === "hidden") this.fsm.mouseEntered();
    };
    this.wakeStrip?.addEventListener("mouseenter", wake);
    this.root.addEventListener("mouseover", () => {
      if (this.collapsed) wake();
    });

    this.islandEl.addEventListener("mousedown", (e) => {
      Sound.resume();
      State.lastActivity = performance.now();
      // A click makes a hover-opened island an ordinary open one.
      this.fsm.userInteracted();
      // A press on Mochi may become a drag out to the desktop.
      if (e.button === 0 && this.isBotHit(e.clientX, e.clientY)) {
        this.botPress = { x: e.clientX, y: e.clientY };
      }
      // Right-click on Mochi opens the wardrobe, and closes it again.
      if (e.button === 2 && this.isBotHit(e.clientX, e.clientY)) {
        this.cancelBotHover();
        this.toggleWardrobe();
        return;
      }
      if (State.mode !== "expanded") {
        this.fsm.click();
        return;
      }
      if (this.isBotHit(e.clientX, e.clientY)) {
        this.cancelBotHover();
        this.engine.slap();
      }
    });

    // No browser menu over Mochi: his right-click is the wardrobe. Everywhere
    // else (the chat field) the webview keeps its own menu.
    this.islandEl.addEventListener("contextmenu", (e) => {
      if (this.isBotHit(e.clientX, e.clientY)) e.preventDefault();
    });

    // Dragging Mochi out of the island puts him on the desktop.
    window.addEventListener("mousemove", (e) => {
      if (this.desktop.carrying) {
        this.desktop.carry(e.clientX, e.clientY);
        return;
      }
      const press = this.botPress;
      if (!press) return;
      if (!(e.buttons & 1)) {
        this.botPress = null;
        return;
      }
      if (Math.hypot(e.clientX - press.x, e.clientY - press.y) <= DRAG_THRESHOLD) return;
      this.botPress = null;
      if (!this.canDragOut()) return;
      this.cancelBotHover();
      this.desktop.pickUp(e.clientX, e.clientY);
    });
    window.addEventListener("mouseup", (e) => {
      this.botPress = null;
      if (this.desktop.carrying) this.desktop.carryEnd(e.clientX, e.clientY);
    });

    // Only keys typed into the island itself land here, never Escape typed in
    // a terminal — so it may fold a waiting card away, as Escape in the notch
    // does on macOS.
    window.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && State.mode === "expanded") {
        if (State.pendingApproval) this.foldApproval();
        else if (!State.isPinned) this.collapse();
      }
      State.lastActivity = performance.now();
    });

    void onDragDrop((e) => this.onDragDrop(e));

    // Outside Tauri (plain browser) drive the cursor from DOM events so the
    // island can be inspected with `npm run dev`.
    if (!IS_TAURI) this.followPageCursor();
  }

  private wireCardInput() {
    this.islandEl.addEventListener('pointerdown', event => {
      State.lastActivity = performance.now();
      const target=event.target as Element|null,label=target?.closest('label') as HTMLLabelElement|null;
      const control=target?.closest('button,input,textarea,select,a,[role="button"]')??label?.control;
      if(this.fsm instanceof CardLifecycle&&control&&!control.matches(':disabled,[aria-disabled="true"]')&&!this.cardHasDecision())this.fsm.setManual(true,this.cardPetPointer.get(State.focusId??'')?.inside??false,true);
      this.fsm.userInteracted();
    });
    this.islandEl.addEventListener('input',()=>{State.lastActivity=performance.now();});
    window.addEventListener('keydown', e => {
      if (e.defaultPrevented) return;
      if (e.key === 'Escape' && State.mode === 'expanded') {
        if (State.pendingApproval) this.foldApproval(); else this.collapse();
      }
    });
    void onDragDrop(e => { if (State.mode === 'expanded') this.onDragDrop(e); });
    // Cursor tracking is local to an explicitly opened card. It cannot reveal it.
    this.followPageCursor();
  }

  /**
   * Takes the cursor from the page's own mouse events instead of Rust's poll.
   * Used where the OS has no global cursor position (Wayland): the events only
   * fire while the pointer is over the island, so leaving the window is
   * reported as a cursor far away, which is what the poll would have said.
   */
  followPageCursor() {
    window.addEventListener("mousemove", (e) => this.onCursor(e.clientX, e.clientY));
    window.addEventListener("mouseout", (e) => {
      if (e.relatedTarget == null) this.onCursor(-10_000, -10_000);
    });
  }

  /**
   * Pointer on/off the island as the compositor sees it (Linux only). Null
   * until the first report, so a platform that never sends it is not gated.
   */
  private pointerInside: boolean | null = null;

  setPointerInside(inside: boolean) {
    this.pointerInside = inside;
    if(this.cardsOnly&&State.mode==='expanded'){if(inside)this.fsm.mouseEntered();else this.fsm.mouseLeft();}
  }

  /** Cursor in window-logical coordinates. */
  onCursor(x: number, y: number) {
    if (this.cardsOnly && State.mode !== 'expanded') { this.wasInIsland = false; return; }
    if ((this.desktop.companionsActive || this.desktop.centerSupported) && State.mode === "hidden") { this.wasInIsland = false; return; }
    // WebKitGTK can deliver a mousemove after the pointer has left the layer
    // surface; trusting it re-enters the island and the auto-close never runs.
    if (this.pointerInside === false) {
      x = -10_000;
      y = -10_000;
    }
    State.mouse = { x, y };
    const rect = this.islandRect();
    State.mouseInIsland = { x: x - rect.x, y: y - rect.y };

    // Windows sends no cursor position with an OLE drag, so the drop sequence is
    // fed from the Win32 cursor poll instead — it runs throughout the drag.
    if (UploadSeq.isActive && !UploadSeq.dropped) {
      UploadSeq.updateCursor(State.mouseInIsland.x, State.mouseInIsland.y);
    }

    const inIsland =
      x >= rect.x - HIT_MARGIN && x <= rect.x + rect.w + HIT_MARGIN &&
      y >= rect.y - HIT_MARGIN && y <= rect.y + rect.h + HIT_MARGIN;

    // Recorded before the state machine hears of it: a transition it makes
    // right away (open on hover) reads where the pointer is, and must not see
    // the pointer as still outside.
    const wasIn = this.wasInIsland;
    this.wasInIsland = inIsland;
    if (inIsland && !wasIn) {
      if (this.fsm.state === "coucou") this.greeting?.hover();
      this.fsm.mouseEntered();
    }
    if (!inIsland && wasIn) {
      this.fsm.mouseLeft();
    }

    // Bot hover → love
    const overBot = State.mode === "expanded" && State.stateOverride == null && this.isBotHit(x, y);
    if (overBot && !this.botHovering) this.botHoverIn(x, y);
    if (!overBot && this.botHovering) this.cancelBotHover();
    this.botHovering = overBot;
    if (this.botHovering) {
      const d = Math.hypot(x - this.botHoverStart.x, y - this.botHoverStart.y);
      if (d > 40) {
        this.botHoverStart = { x, y };
        this.scheduleLove();
      }
    }

    this.ensureRunning();
  }

  /** The greeting and the drop sequence draw a Mochi of their own: not that one. */
  private canDragOut(): boolean {
    if (State.mode === "hidden" || !this.desktop.canPickUp()) return false;
    return !(State.mode === "expanded" && (State.view === "greeting" || this.uploadActive));
  }

  private isBotHit(x: number, y: number): boolean {
    // Out on the desktop, the island's Mochi is invisible: nothing to hit.
    if (State.mochiOnDesktop) return false;
    const rect = this.islandRect();
    const cx = rect.x + this.botCx.value;
    const cy = rect.y + this.botCy.value;
    const radius = this.botSize.value / 2;
    return (x - cx) ** 2 + (y - cy) ** 2 <= radius * radius;
  }

  private botHoverIn(x: number, y: number) {
    if (performance.now() / 1000 - this.lastLoveTime < 6) return;
    this.botHoverStart = { x, y };
    this.engine.blink();
    this.engine.tgEs = 1.08;
    Sound.play("hover");
    this.scheduleLove();
  }

  private scheduleLove() {
    if (this.botHoverTimer != null) window.clearTimeout(this.botHoverTimer);
    this.botHoverTimer = window.setTimeout(() => {
      this.botHoverTimer = null;
      if (!this.botHovering || State.stateOverride != null) return;
      if (performance.now() / 1000 - this.lastLoveTime < 6) return;
      this.lastLoveTime = performance.now() / 1000;
      this.engine.triggerEmote("love");
      Sound.play("love");
    }, 1900);
  }

  private cancelBotHover() {
    if (this.botHoverTimer != null) window.clearTimeout(this.botHoverTimer);
    this.botHoverTimer = null;
    this.engine.tgEs = 1;
  }

  /** Three slaps → dizzy + confused view for 3.3 s, then back. */
  handleDizzy() {
    this.prevViewBeforeConfused = State.view;
    State.stateOverride = "dizzy";
    this.engine.setState("dizzy");
    Sound.play("dizzy");
    this.alert("confused");
    if (this.confusedRecovery != null) window.clearTimeout(this.confusedRecovery);
    this.confusedRecovery = window.setTimeout(() => {
      this.confusedRecovery = null;
      State.stateOverride = null;
      this.engine.setState(State.effectiveState);
      if (State.view === "confused") {
        const fallback = State.defaultView();
        this.setView(this.prevViewBeforeConfused === "confused" ? fallback : this.prevViewBeforeConfused);
      }
      this.engine.triggerEmote("happy");
    }, 3300);
  }

  // ── Frame loop ──────────────────────────────────────────────────────────────

  ensureRunning() {
    this.frames.wake();
  }

  private renderFrame(dt: number, nowMs: number): boolean {

    this.width.step(dt, nowMs);
    this.height.step(dt, nowMs);
    this.radius.step(dt, nowMs);
    this.applyGeometry();

    if (this.dirty) {
      this.dirty = false;
      this.syncDom();
    }

    this.updateBotTargets();
    this.botCx.step(dt);
    this.botCy.step(dt);
    this.botSize.step(dt);

    const greetingActive = State.mode === "expanded" && State.view === "greeting";
    if (greetingActive && this.greetingCanvas && this.greeting) {
      const gctx = this.greetingCanvas.getContext("2d");
      if (gctx) {
        const dpr = Math.min(2, window.devicePixelRatio || 1);
        if (this.greetingCanvas.width !== Math.round(EXPANDED_W * dpr)) {
          this.greetingCanvas.width = Math.round(EXPANDED_W * dpr);
          this.greetingCanvas.height = Math.round(150 * dpr);
        }
        gctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        this.greeting.draw(gctx);
      }
    } else {
      // Kept running even while the drop canvas is up, so the island's own Mochi
      // is already in the right place the moment the canvas fades out.
      this.drawBot(dt);
    }

    const uploadActive = this.uploadActive;
    if (uploadActive) this.uploadCanvas.draw(UploadSeq.frame(), nowMs / 1000);
    this.uploadCanvas.el.classList.toggle("on", uploadActive);
    this.viewsEl.classList.toggle("hidden-by-upload", uploadActive);

    tickMiniBots(dt);
    // A ticker scroll that loses its frames freezes mid-way, rows overlapping.
    const viewAnimating = this.views.get(State.view)?.tick?.(nowMs) === true;
    if (UploadSeq.isActive) this.stepSequence();
    this.updateCountdown(nowMs);

    // Nothing is drawn while the island is hidden, so nothing may keep the loop
    // alive either. This used to read `... || this.engine.busy || State.mode !==
    // "hidden"`, and engine.busy is permanently true for any state with a
    // looping animation — breathing, ratelimit sweat, sleeping z's, the search
    // sweep — so a hidden island went on burning frames in exactly the states it
    // spends most of its life in. Geometry still has to finish retracting.
    const settling =
      this.width.animating || this.height.animating || this.radius.animating;
    const botMoving = !this.botCx.settled || !this.botCy.settled || !this.botSize.settled;
    // Closed, only the folding — and Mochi reaching his place in the closed island.
    const busy = State.mode === "hidden"
      ? settling || (closedIsland(State.settings.closedIsland) === "mochi" &&
        (botMoving || nowMs < this.closedAwakeUntil))
      : settling ||
        !this.botCx.settled || !this.botCy.settled || !this.botSize.settled ||
        greetingActive || this.engine.busy || UploadSeq.isActive || viewAnimating;

    if (!busy) Sound.idle();
    return busy;
  }

  private updateBotTargets() {
    let p = botPosition(State.mode, State.view, this.height.value, State.uploadProgress);
    // The closed island with Mochi in it, as on a Mac without a notch.
    if (State.mode === "hidden" && closedIsland(State.settings.closedIsland) === "mochi") {
      p = { cx: this.width.value / 2, cy: this.height.value / 2, diameter: CLOSED_BOT_D, opacity: 1 };
    }
    this.botCx.target = p.cx;
    this.botCy.target = p.cy;
    this.botSize.target = p.diameter / 0.6;

    const greetingActive = State.mode === "expanded" && State.view === "greeting";
    // The drop canvas draws its own Mochi; two of them would overlap. Out on the
    // desktop, he isn't here at all.
    const away = State.mochiOnDesktop;
    const visible = p.opacity > 0 && !greetingActive && !this.uploadActive && !away;
    this.botCanvas.style.opacity = visible ? "1" : "0";

    if (State.mode === "expanded" && State.view !== "uploading" && !greetingActive && !this.uploadActive && !away) {
      const d = p.diameter;
      const color = botGlowColor(State.effectiveState);
      this.botGlow.style.display = "block";
      this.botGlow.style.width = `${d * 2.2}px`;
      this.botGlow.style.height = `${d * 2.2}px`;
      this.botGlow.style.left = `${this.botCx.value - d * 1.1}px`;
      this.botGlow.style.top = `${this.botCy.value - d * 1.1}px`;
      this.botGlow.style.background = `radial-gradient(circle, ${color} 0%, transparent 62%)`;
      this.botGlow.style.opacity = String(botGlowOpacity(State.effectiveState));
    } else {
      this.botGlow.style.display = "none";
    }
  }

  private drawBot(dt: number) {
    const size = this.botSize.value;
    const w = Math.max(1, Math.round(size));
    const hCss = w + BOT_OVERHANG;
    const wCss = w + BOT_SIDE * 2;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    // Drawn at the current ratio, so a bitmap sized for another monitor's
    // would show Mochi too big and cut, or too small.
    if (this.canvasPx !== w || this.canvasDpr !== dpr) {
      this.canvasPx = w;
      this.canvasDpr = dpr;
      this.botCanvas.width = Math.round(wCss * dpr);
      this.botCanvas.height = Math.round(hCss * dpr);
      this.botCanvas.style.width = `${wCss}px`;
      this.botCanvas.style.height = `${hCss}px`;
    }
    this.botCanvas.style.left = `${this.botCx.value - wCss / 2}px`;
    this.botCanvas.style.top = `${this.botCy.value - BOT_OVERHANG / 2 - hCss / 2}px`;

    const ctx = this.botCanvas.getContext("2d");
    if (!ctx) return;

    const focus = State.focusTask;
    // A new Coucou waits: over an idle or sleeping Mochi, the blue and the arrow
    // badge (whats-new.ts). Anything Mochi has to say comes first.
    this.engine.setUpdateHint(this.updateHintOn() ? UPDATE_BLUE_RGB : null);
    // While a plan card is open Mochi wears the plan's colour, like its pill.
    this.engine.bodyColor = planCardOpen()
      ? hexToRGB(openPlanColor())
      : this.engine.showsUpdateHint
        ? UPDATE_BLUE_RGB
        : focus?.isIntegration
          ? hexToRGB(focus.color)
          : null;
    this.engine.particleOverhang = BOT_OVERHANG;
    this.engine.lookX = this.lookX();
    this.engine.lookY = this.lookY();
    if (this.engine.morph > 0.3) {
      this.engine.slotHTarget = State.fileDragOver ? 0.2 : 0;
    } else {
      this.engine.slotHTarget = 0;
      if (this.engine.morph < 0.05) {
        this.engine.slotH = 0;
        this.engine.slotHVel = 0;
      }
    }
    // Only the main Mochi is dressed — the one of the main tool's pill (Settings →
    // Active pills): a focused integration pill shows its own colours, unless
    // the wardrobe is open (BotCanvasView.showOutfit, macOS).
    // In the wardrobe the hovered outfit swaps in at once, without the drop-in.
    const inWardrobe = State.mode === "expanded" && State.view === "wardrobe";
    const mainFocused = State.focusId == null || State.focusId === State.mainPillId;
    const showOutfit = mainFocused || State.mode !== "expanded" || inWardrobe;
    const outfit = State.wardrobePreview ?? this.seasons.get(parseOutfit(State.settings.mochiOutfit));
    this.engine.setOutfit(showOutfit ? outfit : "none", !inWardrobe);
    // Dances while music plays: always in the compact island, expanded only on
    // the music pill's card (BotCanvasView, macOS). Asked every frame.
    this.engine.setDancing(islandDances({
      music: State.spotifyPlaying,
      state: State.effectiveState,
      mode: State.mode,
      view: State.view,
      focusId: State.focusTask?.id,
    }));

    this.engine.update(dt);
    // Cleared in device pixels, the whole canvas. At a fractional scale (150 %)
    // the canvas is a whole number of pixels but `hCss * dpr` is not: clearing
    // in CSS units left the last row half-cleared, and whatever once passed
    // through it (a hat in a roll) piled up there into a coloured bar.
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, this.botCanvas.width, this.botCanvas.height);
    ctx.setTransform(dpr, 0, 0, dpr, BOT_SIDE * dpr, 0);
    ctx.save();
    this.engine.applyDance(ctx, w, hCss);
    this.engine.draw(ctx, w, hCss);
    ctx.restore();
  }

  /** BotCanvasView.lookX / lookY — tanh of the distance to the bot. */
  private lookX(): number {
    // In the closed island the cursor isn't followed: he looks around by himself.
    if (State.mode === "hidden") return this.closedLook.x;
    const rect = this.islandRect();
    const botScreenX = rect.x + this.botCx.value;
    return Math.tanh((State.mouse.x - botScreenX) / 260);
  }

  private lookY(): number {
    if (State.mode === "hidden") return this.closedLook.y;
    return -Math.tanh((State.mouse.y - this.botCy.value) / 200);
  }

  private updateCountdown(nowMs: number) {
    // The state machine's own deadline, so the bar follows an auto-close delay
    // edited while the countdown runs.
    const dueAt = this.fsm.homeCollapseDueAt;
    if (State.mode !== "expanded" || State.isPinned || dueAt == null) {
      this.countdown.style.width = "0px";
      return;
    }
    const autoClose = this.fsm.homeToPetitDelay;
    const windowS = Math.min(10, autoClose * 0.6);
    const remaining = (dueAt - nowMs) / 1000;
    this.countdown.style.width =
      remaining < windowS ? `${Math.max(0, clamp(remaining / windowS, 0, 1) * 160)}px` : "0px";
  }

  // ── DOM sync ────────────────────────────────────────────────────────────────

  private syncDom() {
    if((State.view==='approval'||State.view==='question')&&!State.pendingApproval){
      // Ending a request can fold the card before its next frame. A normal
      // setView would force it open again, displaying an unrelated overview.
      if(this.cardsOnly){State.view=State.defaultView();this.collapse();}
      else this.setView(State.defaultView());
      return;
    }
    const expanded = State.mode === "expanded";
    const greetingActive = expanded && State.view === "greeting";
    // The dashboard owns its avatar; the floating bot would cover its metrics.
    this.botCanvas.hidden=this.botGlow.hidden=this.cardsOnly&&State.view==='overview';

    const live = expanded && !greetingActive;
    this.contentEl.style.opacity = live ? "1" : "0";
    // While the drop sequence owns the body its buttons are painted on the canvas
    // underneath, so only the header may keep taking clicks up here.
    this.contentEl.style.pointerEvents = live && !this.uploadActive ? "auto" : "none";
    this.header.el.style.pointerEvents = live ? "auto" : "none";
    if (this.greetingCanvas) this.greetingCanvas.style.display = greetingActive ? "block" : "none";

    // Leaving the greeting, however it ends, lets its sound fade out.
    if (this.greetingShown && !greetingActive) this.greeting?.leave();
    this.greetingShown = greetingActive;
    // A wardrobe try-on never outlives the wardrobe.
    if (State.wardrobePreview && !(expanded && State.view === "wardrobe")) State.wardrobePreview = null;

    this.header.sync();
    for (const [name, view] of this.views) {
      const on = name === State.view;
      view.el.classList.toggle("on", on);
      if (on) view.sync();
    }

    // Chat and the explicit email draft form accept text input.
    const keyboardView=State.mode==='expanded'&&(TYPING_VIEWS.has(State.view) || State.view === 'mail')?State.view:'';
    if (this.keyboardView !== keyboardView) {
      this.keyboardView = keyboardView;
      if (keyboardView) {
        void Bridge.focusWindow(true);
        const view=State.view;window.setTimeout(() => {if(State.mode==='expanded'&&State.view===view&&document.hasFocus())this.views.get(view)?.focus?.();}, 120);
      } else {
        this.fsm.editing=false;
        void Bridge.focusWindow(false);
      }
    }

    // Compact mini grid
    const showGrid = State.mode === "compact";
    if (this.miniGrid) this.miniGrid.style.opacity = showGrid ? "1" : "0";
    if (showGrid && this.miniGrid) {
      const others = State.otherTasks.slice(0, 6);
      const key = others.map((t) => t.id).join("|");
      if (this.miniGrid.dataset.key !== key) {
        this.miniGrid.dataset.key = key;
        this.miniGrid.replaceChildren();
        for (const t of others) {
          this.miniGrid.append(createMiniBot(t, 13));
        }
        pruneMiniBots();
      }
    }

    // Compact Claude plan indicator
    const showPlan = claudeCompactPillVisible();
    this.compactPlan.style.opacity = showPlan ? "1" : "0";
    this.compactPlan.style.pointerEvents = showPlan ? "auto" : "none";
    if (showPlan) {
      const others = State.otherTasks.slice(0, 4);
      this.compactPlan.style.right = others.length > 0 ? "58px" : "20px";
      const pct = dominantPct(State.planUsage);
      const color = planColor(pct);
      this.compactPlan.style.setProperty("--plan", color);
      this.compactPlanLabel.textContent = pct != null ? `${Math.round(pct)}%` : "—";
    }

    this.updateClock();

    syncMiniBotStates(State.tasks);
    this.engine.setState(State.effectiveState);
  }

  /** The clock sits in the middle of the compact island, where the notch is on a Mac. */
  private updateClock() {
    this.updateClosed();
    const on = State.mode === "compact" && State.settings.showClock;
    this.clockEl.style.opacity = on ? "1" : "0";
    if (!on) return;
    const now = new Date();
    const date = now.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" });
    const time = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const text = `${date}  ${time}`;
    if (this.clockEl.textContent !== text) this.clockEl.textContent = text;
  }

  /** Applies settings coming from Rust at boot. */
  applySettings() {
    // The closed island may have changed: what it shows, or whether it shows.
    this.closedKey = "";
    this.updateClosed();
    if (State.mode === "hidden") {
      this.animateGeometry(true);
      if (this.collapsed) this.sendCollapsedSize();
    }
    this.scheduleClosedLife();
    Sound.setEnabled(State.settings.soundEnabled);
    Sound.setVolume(State.settings.soundVolume);
    this.fsm.homeToPetitDelay = State.settings.autoCloseInterval;
    this.fsm.petitToHiddenDelay = this.cardsOnly ? 0 : State.settings.companionMode ? 2 : 60;
    this.fsm.openOnHover = !this.cardsOnly && State.settings.openOnHover;
    State.notify();
    // ponytail: one timer for the life of the window; a minute is the clock's finest tick.
    this.clockTimer ??= window.setInterval(() => this.updateClock(), 10_000);
  }

  get panelSize() {
    return { w: PANEL_W, h: PANEL_H };
  }

  get chatHeight() {
    return chatPromptHeight(State.chatHistory.length);
  }
}
