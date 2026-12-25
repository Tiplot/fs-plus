// Mode Work : suit les outils que l'IA utilise sur le PC, montre les changements et peut tout bloquer.
// La personne écrit et envoie elle-même ses messages : rien n'est envoyé à sa place.
// Les demandes d'accord de l'application restent actives. Rien n'est enregistré, sauf le mode choisi.
{
  const CHATS = 'https://api.francestudent.org/chats/';
  const KEY = 'fsplus-work';
  const MODES = { off: 'Chat', plan: 'Plan', build: 'Build' };
  // Liste fermée : en Plan, un outil inconnu est refusé.
  const READERS = new Set(['list_directory', 'read_file', 'search_files']);
  const NOTES = {
    plan:
      '\n\n(Mode Work, Plan : analyse le projet avec tes outils de lecture, sans rien modifier ni ' +
      'lancer de commande. Termine par un plan court, étape par étape, que je pourrai valider.)',
    build:
      '\n\n(Mode Work, Build : réalise la tâche dans mon dossier de travail avec tes outils. Lis avant ' +
      'de modifier, fais des changements ciblés, vérifie le résultat, puis résume ce qui a changé. ' +
      'Demande-moi avant toute action destructive.)',
    off: '\n\n(Le mode Work est terminé, ses consignes ne s\'appliquent plus.)',
  };
  const LIMIT = 200;
  const TEXT = 6000;

  const next = window.fetch;
  const told = new Map();
  const steps = [];
  let mode = 'off';
  let stopped = false;
  let toolsMissing = false;
  let ui = null;
  let last = 'build'; // choix repris en revenant sur Work
  let panelOpen = null; // null : le panneau s'ouvre à la première action

  try {
    const saved = localStorage.getItem(KEY);
    if (Object.hasOwn(MODES, saved ?? '')) mode = saved;
  } catch {
    // Stockage indisponible : le mode repart sur Chat.
  }
  if (mode !== 'off') last = mode;

  const el = (tag, className, text) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text; // jamais de HTML venant de l'IA ou d'un fichier
    return node;
  };
  const short = (text) =>
    text.length > TEXT ? `${text.slice(0, TEXT)}\n… (${text.length - TEXT} caractères masqués)` : text;

  // Différence ligne par ligne : [' ', '-' ou '+', texte].
  const diff = (before, after) => {
    const a = before === '' ? [] : before.split(/\r?\n/);
    const b = after === '' ? [] : after.split(/\r?\n/);
    if (a.length * b.length > 250000) {
      return [...a.map((l) => ['-', l]), ...b.map((l) => ['+', l])];
    }
    const size = Array.from({ length: a.length + 1 }, () => new Uint32Array(b.length + 1));
    for (let i = a.length - 1; i >= 0; i--) {
      for (let j = b.length - 1; j >= 0; j--) {
        size[i][j] = a[i] === b[j] ? size[i + 1][j + 1] + 1 : Math.max(size[i + 1][j], size[i][j + 1]);
      }
    }
    const lines = [];
    let i = 0;
    let j = 0;
    while (i < a.length || j < b.length) {
      if (i < a.length && j < b.length && a[i] === b[j]) {
        lines.push([' ', a[i++]]);
        j++;
      } else if (i < a.length && (j === b.length || size[i + 1][j] >= size[i][j + 1])) {
        lines.push(['-', a[i++]]);
      } else {
 lines.push(['+', b[j++]]);
      }
    }
    return lines;
  };

  const changes = (step) => {
    const { name, args } = step;
    if (name === 'edit_file') return diff(String(args.old_text ?? ''), String(args.new_text ?? ''));
    if (name === 'write_file') return diff('', String(args.content ?? ''));
    return null;
  };

  const ICONS = { running: '…', done: '✓', failed: '✕', blocked: '⊘' };
  const LABELS = {
    list_directory: 'Liste',
    read_file: 'Lecture',
    search_files: 'Recherche',
    edit_file: 'Modification',
    write_file: 'Écriture',
    run_command: 'Commande',
  };

  const draw = (step) => {
    const { args } = step;
    const box = el('details', 'fw-step');
    box.dataset.state = step.state;
    const head = el('summary');
    head.append(
      el('i', '', ICONS[step.state]),
      el('b', '', LABELS[step.name] ?? step.name),
      el('span', '', String(args.command ?? args.path ?? args.query ?? '')),
    );
    box.append(head);
    const lines = changes(step);
    if (lines) {
      if (step.name === 'write_file') box.append(el('small', '', 'Contenu écrit (ancienne version non affichée)'));
      const code = el('pre');
      for (const [sign, line] of lines.slice(0, 400)) {
 const kind = sign === '+' ? 'fw-add' : sign === '-' ? 'fw-del' : '';
        code.append(el('div', kind, `${sign} ${line}`));
      }
      if (lines.length > 400) code.append(el('div', '', `… ${lines.length - 400} lignes masquées`));
      box.append(code);
    }
    if (step.output) box.append(el('pre', '', short(step.output)));
    return box;
  };

  const show = (step) => {
    if (!ui) return;
    const old = step.node;
    step.node = draw(step);
    if (old?.isConnected) {
      step.node.open = old.open;
      old.replaceWith(step.node);
    } else {
      ui.list.append(step.node);
      ui.list.scrollTop = ui.list.scrollHeight;
    }
  };

  // Zone de saisie de l'application, repérée comme dans glass/src/lib.rs : premier parent arrondi.
  const findComposer = () => {
    const fields = [...document.querySelectorAll('textarea,[contenteditable=true]')].filter(
      (f) => !f.closest('[role=dialog]'),
    );
    const field = fields.find((f) => f.closest('.app-composer-bar')) ?? fields[0];
    let box = field?.parentElement;
    for (let i = 0; box && i < 6; i++, box = box.parentElement) {
      if (parseFloat(getComputedStyle(box).borderTopLeftRadius) >= 16) return box;
    }
    return null;
  };

  // La barre Plan / Build suit la zone de saisie, sans modifier les éléments gérés par l'application.
  let following = false;
  let composer = null;
  let place = '';
  const track = () => {
    if (mode === 'off') {
      following = false;
      composer?.removeAttribute('data-fs-composer');
      composer = null;
      ui.dock.hidden = true;
      return;
    }
    if (!composer?.isConnected) {
      composer = findComposer();
      composer?.setAttribute('data-fs-composer', '');
    }
    const r = composer?.getBoundingClientRect();
    ui.dock.hidden = !r?.width;
    if (r?.width) {
      const now = `${r.left} ${r.bottom} ${r.width}`;
      if (now !== place) {
 place = now;
        // Marge de 20 px : les boutons restent dans l'arrondi du verre.
        ui.dock.style.left = `${r.left + 20}px`;
        ui.dock.style.top = `${r.bottom - 38}px`;
 ui.dock.style.width = `${r.width - 40}px`;
      }
    }
    requestAnimationFrame(track);
  };
  const follow = () => {
    if (following || mode === 'off') return;
    following = true;
    requestAnimationFrame(track);
  };

  const refresh = () => {
    if (!ui) return;
    const work = mode !== 'off';
    const open = work && (panelOpen ?? steps.length > 0);
    document.documentElement.toggleAttribute('data-fs-work', work);
    document.documentElement.toggleAttribute('data-fs-panel', open);
    for (const button of ui.modes) {
      const { mode: value } = button.dataset;
      button.setAttribute('aria-pressed', String(value === mode || (value === 'work' && work)));
    }
    ui.panel.hidden = !open;
    ui.side.hidden = !work;
    ui.actions.textContent = `Actions ${steps.length}`;
    ui.actions.setAttribute('aria-expanded', String(open));
    ui.stop.hidden = !stopped && !steps.length;
    ui.stop.textContent = stopped ? 'Reprendre' : 'Stop';
    follow();
    const files = new Set(
      steps
        .filter((s) => s.state === 'done' && ['edit_file', 'write_file'].includes(s.name))
        .map((s) => s.args.path),
    );
    const running = steps.some((s) => s.state === 'running');
    if (stopped) {
      ui.status.textContent = running
        ? 'Arrêté. L\'action déjà lancée peut encore se terminer.'
        : 'Arrêté : les prochaines actions sont refusées.';
    } else if (toolsMissing) {
      ui.status.textContent = 'Outils absents : active-les dans Paramètres > Ordinateur.';
    } else if (running) {
      ui.status.textContent = 'Action en cours ou en attente de ton accord…';
    } else if (steps.length) {
      ui.status.textContent = `${steps.length} action(s), ${files.size} fichier(s) modifié(s)`;
    } else {
      ui.status.textContent =
        mode === 'plan'
          ? 'Lecture seule. Décris ta tâche dans le chat.'
   : 'Décris ta tâche dans le chat, puis suis les actions ici.';
    }
  };

  const record = (name, args) => {
    const step = { name, args, state: 'running', output: '' };
    steps.push(step);
    if (steps.length > LIMIT) steps.shift().node?.remove();
    show(step);
    refresh();
    return step;
  };
  const finish = (step, state, output) => {
    step.state = state;
    step.output = output;
    show(step);
    refresh();
  };

  const refuse = (step, reason) => {
    finish(step, 'blocked', reason);
    return new Response(JSON.stringify({ output: reason, isError: true }), {
      headers: { 'content-type': 'application/json', 'Tauri-Response': 'ok' },
    });
  };

  // Un appel illisible n'a pas de nom : il est donc refusé en Plan.
  const readCall = (options) => {
    try {
      const call = JSON.parse(options.body);
      const args = call.arguments && typeof call.arguments === 'object' ? call.arguments : {};
      return { name: String(call.name ?? 'inconnu'), args };
    } catch {
      return { name: 'inconnu', args: {} };
    }
  };

  const tool = async (input, options) => {
    const { name, args } = readCall(options);
    const step = record(name, args);
    if (stopped) {
      return refuse(step, 'The user stopped the task. Do not call any more tools. Summarize what was done.');
    }
    if (mode === 'plan' && !READERS.has(name)) {
      return refuse(step, 'Refused: Plan mode is read-only. Do not retry. Present the plan; the user can switch to Build.');
    }
    try {
      const response = await next.call(window, input, options);
      // Lecture à part : l'application reçoit la réponse d'origine sans attendre.
      response
        .clone()
        .json()
        .then((result) => {
          const output = typeof result === 'string' ? result : (result?.output ?? '');
   const ok = response.ok && response.headers.get('Tauri-Response') !== 'error' && !result?.isError;
          finish(step, ok ? 'done' : 'failed', typeof output === 'string' ? output : JSON.stringify(output));
        })
 .catch(() => finish(step, response.ok ? 'done' : 'failed', ''));
      return response;
    } catch (e) {
      finish(step, 'failed', String(e?.message ?? e));
      throw e;
    }
  };

  // Ajoute la consigne du mode au message que la personne vient d'envoyer.
  const message = (url, options) => {
    const path = url.slice(CHATS.length).split('?')[0];
    if (!/^(stream|[0-9a-f-]{36})$/.test(path)) return options;
    const body = JSON.parse(options.body);
    const field = path === 'stream' ? 'initialContent' : 'content';
    if (body.toolResults?.length || typeof body[field] !== 'string' || !body[field]) return options;
    stopped = false; // un nouveau message relance la tâche
    toolsMissing = mode !== 'off' && !body.clientTools?.length;
    refresh();
    const chat = path === 'stream' ? body.chatId : path;
    const before = told.get(chat) ?? 'off';
    if (before === mode || toolsMissing) return options;
    if (chat) told.set(chat, mode);
    body[field] += NOTES[mode];
    return { ...options, body: JSON.stringify(body) };
  };

  window.fetch = function (input, options) {
    const url = typeof input === 'string' ? input : (input?.href ?? '');
    if (options?.method === 'POST') {
      if (mode !== 'off' && url.includes('ipc') && url.endsWith('/desktop_tools_run')) {
 return tool(input, options);
      }
      if (url.startsWith(CHATS) && typeof options.body === 'string') {
 let sent = options;
 try {
          sent = message(url, options);
 } catch {
   // Le message d'origine part tel quel.
 }
        return next.call(window, input, sent);
      }
    }
    return next.apply(window, arguments);
  };

  const CSS = `
    #fw-modes { position: fixed; top: 5px; left: 50%; transform: translateX(-50%); z-index: 2147483001;
      display: flex; gap: 2px; padding: 2px; border-radius: 10px; pointer-events: auto; font-size: 12px;
      color: var(--foreground); background: color-mix(in srgb, var(--foreground) 9%, transparent); }
    #fw-modes button { padding: 3px 14px; border-radius: 8px; cursor: pointer; color: var(--muted-foreground); }
    #fw-modes button[aria-pressed=true] { background: color-mix(in srgb, var(--foreground) 15%, transparent);
      color: var(--foreground); font-weight: 600; }
    #fw-modes #fw-side { padding: 3px 9px; }
    #fw-modes [hidden], #fw-dock[hidden], #fw-dock [hidden] { display: none; }

    /* Ligne du bas de la zone de saisie */
    #fw-dock { position: fixed; z-index: 30; display: flex; align-items: center; gap: 4px; height: 30px;
      font-size: 12px; color: var(--muted-foreground); pointer-events: none; }
    #fw-dock button { flex: none; padding: 4px 10px; border-radius: 6px; cursor: pointer; pointer-events: auto; }
    #fw-dock button:hover { background: color-mix(in srgb, var(--foreground) 8%, transparent); }
    #fw-dock button[aria-pressed=true] { color: var(--foreground); font-weight: 600;
      background: color-mix(in srgb, var(--foreground) 12%, transparent); }
    #fw-dock .fw-stop { background: #c42b1c; color: #fff; }
    #fw-dock .fw-status { flex: 1; min-width: 0; padding: 0 8px; overflow: hidden; text-align: right;
      text-overflow: ellipsis; white-space: nowrap; }
    #fw-modes button:focus-visible, #fw-dock button:focus-visible { outline: 2px solid var(--ring); }

    /* Place pour la ligne Plan / Build, avec ou sans verre */
    html[data-fs-work] [data-fs-composer][data-fs-composer] { padding-bottom: 42px !important; }

    /* Liquid Glass allumé : ses fonds restent visibles, seule la marge gauche change. */
    html[data-lg-on][data-fs-work]:not([data-fs-side]) main.bg-background.bg-background { margin-left: 8px; }
    html[data-lg-on] #fw-panel { background: color-mix(in srgb, var(--popover) 45%, transparent);
      backdrop-filter: blur(22px) saturate(1.4); border-radius: var(--lg-radius);
      box-shadow: var(--lg-edge), 0 1px 14px rgba(0, 0, 0, var(--lg-shadow)); }
    html[data-lg-on] #fw-modes { backdrop-filter: blur(14px) saturate(1.3); box-shadow: var(--lg-edge); }

    /* Liquid Glass éteint : fond uni. Un rayon de 16 px garde le repérage de la zone de saisie. */
    html:not([data-lg-on])[data-fs-work][data-fs-work][data-fs-work] main {
      margin: 0 6px 6px !important; border-radius: 10px !important; box-shadow: none !important;
      background: color-mix(in srgb, var(--background) 94%, var(--foreground)) !important; }
    html:not([data-lg-on])[data-fs-work] [data-fs-composer][data-fs-composer][data-fs-composer][data-fs-composer] {
      border-radius: 16px !important; box-shadow: none !important;
      border-color: color-mix(in srgb, var(--foreground) 12%, transparent) !important;
      background: color-mix(in srgb, var(--background) 88%, var(--foreground)) !important; }

    /* Accueil de l'application (logo, bonjour, liens), centré */
    html[data-fs-work] .app-shell .max-w-3xl:has(> nav) > .text-xl { text-align: center; }
    html[data-fs-work] .app-shell .max-w-3xl:has(> nav) > nav { justify-content: center; }

    /* Barre latérale rangée hors de l'écran : le verre continue de mesurer sa taille. */
    html[data-fs-work]:not([data-fs-side]) [data-side] > .fixed { left: -100vw !important; visibility: hidden; }
    html[data-fs-work]:not([data-fs-side]) [data-side] > :not(.fixed) { width: 0 !important; }
    #fw-panel { position: fixed; top: 44px; right: 12px; bottom: 12px; width: 350px; z-index: 40;
      display: flex; flex-direction: column; gap: 10px; padding: 14px; border-radius: 18px; font-size: 13px;
      color: var(--foreground); background: color-mix(in srgb, var(--popover) 95%, transparent);
      box-shadow: 0 8px 28px rgba(0, 0, 0, .25), inset 0 0 0 1px rgba(128, 128, 128, .22); }
    #fw-panel[hidden] { display: none; }
    .fw-head { display: flex; align-items: center; gap: 8px; }
    .fw-head b { flex: 1; font-size: 15px; font-weight: 600; }
    .fw-head .lg-button { margin: 0; padding: 5px 10px; }
    .fw-list { flex: 1; min-height: 0; overflow: auto; }
    .fw-step { padding: 7px 0; border-bottom: 1px solid color-mix(in srgb, var(--foreground) 10%, transparent); }
    .fw-step summary { display: flex; gap: 7px; cursor: pointer; list-style: none; }
    .fw-step summary i { width: 14px; font-style: normal; text-align: center; }
    .fw-step summary b { font-weight: 600; }
    .fw-step summary span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
      white-space: nowrap; color: var(--muted-foreground); }
    .fw-step[data-state=done] i { color: #2aa35a; }
    .fw-step[data-state=failed] i, .fw-step[data-state=blocked] i { color: #e0483a; }
    .fw-step pre { max-height: 260px; margin-top: 7px; padding: 8px; overflow: auto; border-radius: 8px;
      font: 11px/1.5 Consolas, monospace; white-space: pre-wrap; overflow-wrap: anywhere;
      background: color-mix(in srgb, var(--foreground) 6%, transparent); }
    .fw-add { background: rgba(42, 163, 90, .2); }
    .fw-del { background: rgba(224, 72, 58, .2); }
    @media (min-width: 1000px) { html[data-fs-panel] .app-shell { padding-right: 372px; } }
    @media (max-width: 999px) { #fw-panel { top: auto; height: 34vh; bottom: 150px; } }`;

  const mount = () => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(CSS);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];

    const bar = el('div');
    bar.id = 'fw-modes';
    bar.setAttribute('role', 'group');
    bar.setAttribute('aria-label', 'Mode Work');
    const modes = Object.entries({ off: 'Chat', work: 'Work', plan: 'Plan', build: 'Build' }).map(([value, label]) => {
      const button = el('button', '', label);
      button.type = 'button';
      button.dataset.mode = value;
      button.title = {
        off: 'Chat classique',
        work: 'Travailler sur un projet',
        plan: 'Lecture seule',
 build: 'Avec modifications',
      }[value];
      button.addEventListener('click', (e) => {
        if (!e.isTrusted) return; // un script de la page ne peut pas quitter Plan par un faux clic
        mode = value === 'work' ? last : value;
        if (mode !== 'off') last = mode;
 toolsMissing = false;
        try {
   localStorage.setItem(KEY, mode);
 } catch {
   // Le mode reste valable jusqu'à la fermeture.
 }
        refresh();
      });
      return button;
    });
    const side = el('button', '', '☰');
    side.id = 'fw-side';
    side.type = 'button';
    side.title = 'Afficher ou masquer la barre latérale';
    side.setAttribute('aria-label', side.title);
    side.addEventListener('click', () => {
      side.setAttribute('aria-pressed', String(document.documentElement.toggleAttribute('data-fs-side')));
    });
    bar.append(side, modes[0], modes[1]);

    const panel = el('aside');
    panel.id = 'fw-panel';
    panel.setAttribute('aria-label', 'Suivi du mode Work');
    const head = el('div', 'fw-head');
    const clear = el('button', 'lg-button', 'Effacer');
    const close = el('button', 'lg-button', 'Fermer');
    const actions = el('button', '', 'Actions 0');
    const stop = el('button', 'fw-stop', 'Stop');
    clear.type = close.type = actions.type = stop.type = 'button';
    close.addEventListener('click', () => {
      panelOpen = false;
      refresh();
    });
    actions.addEventListener('click', () => {
      panelOpen = panel.hidden;
      refresh();
    });
    const status = el('div', 'fw-status');
    status.setAttribute('role', 'status');
    const list = el('div', 'fw-list');
    clear.addEventListener('click', () => {
      steps.length = 0;
      list.replaceChildren();
      refresh();
    });
    stop.addEventListener('click', (e) => {
      if (!e.isTrusted) return;
      stopped = !stopped;
      refresh();
    });
    head.append(el('b', '', 'Actions'), clear, close);
    panel.append(head, list);
    const dock = el('div');
    dock.id = 'fw-dock';
    dock.hidden = true;
    dock.append(modes[2], modes[3], status, actions, stop);
    document.body.append(bar, dock, panel);
    ui = { modes, side, dock, actions, panel, stop, status, list };
    steps.forEach(show);
    refresh();
  };
  const safeMount = () => {
    try {
      mount();
    } catch (e) {
      window.chrome.webview.postMessage(`fsplus:report:mode Work non affiché : ${e?.message ?? e}`);
    }
  };
  if (document.readyState === 'loading') addEventListener('DOMContentLoaded', safeMount);
  else safeMount();
}
