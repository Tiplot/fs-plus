// Contrôle la logique du mode Work, sans l'application : node --test tools/work.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const code = readFileSync(new URL('../loader/src/work.js', import.meta.url), 'utf8');
const IPC = 'http://ipc.localhost/desktop_tools_run';
const CHAT = 'https://api.francestudent.org/chats/';
const ID = '01234567-89ab-cdef-0123-456789abcdef';

function load(mode) {
  const sent = [];
  const window = {
    fetch: async (url, options) => {
      sent.push({ url, options });
      return new Response(JSON.stringify({ output: 'ok', isError: false }), {
 headers: { 'Tauri-Response': 'ok' },
      });
    },
  };
  vm.runInNewContext(code, {
    window,
    Response,
    localStorage: { getItem: () => mode, setItem() {} },
    document: { readyState: 'loading' },
    addEventListener() {},
  });
  const post = (url, body) =>
    window.fetch(url, { method: 'POST', body: typeof body === 'string' ? body : JSON.stringify(body) });
  return { sent, post };
}

test('Plan laisse passer la lecture', async () => {
  const { sent, post } = load('plan');
  const answer = await post(IPC, { name: 'read_file', arguments: { path: 'a.txt' } });
  assert.equal((await answer.json()).output, 'ok');
  assert.equal(sent.length, 1);
});

test('Plan refuse écriture, commandes, outils inconnus et appels illisibles', async () => {
  const { sent, post } = load('plan');
  for (const name of ['edit_file', 'write_file', 'run_command', 'autre']) {
    const command = name === 'run_command' ? 'fsplus click 1 1' : undefined;
    const answer = await post(IPC, { name, arguments: { command } });
    assert.equal((await answer.json()).isError, true);
  }
  assert.equal((await (await post(IPC, 'illisible')).json()).isError, true);
  assert.equal(sent.length, 0);
});

test('chaque agent a ses droits', async () => {
  const rights = { codeur: ['edit_file'], testeur: ['run_command'], reviewer: [] };
  for (const [agent, can] of Object.entries(rights)) {
    const { post } = load(agent);
    for (const name of ['edit_file', 'run_command', 'autre']) {
      const { isError } = await (await post(IPC, { name, arguments: { command: 'dir' } })).json();
      assert.equal(isError, !can.includes(name), `${agent} ${name}`);
    }
  }
});

test('Équipe : les droits suivent le rôle, remis à zéro à chaque message', async () => {
  const { sent, post } = load('equipe');
  const call = async (name, command) =>
    (await (await post(IPC, { name, arguments: { command } })).json()).isError;
  assert.equal(await call('edit_file'), true);
  assert.equal(await call('run_command', 'fswork role codeur'), false);
  assert.equal(await call('edit_file'), false);
  assert.equal(await call('run_command', 'dir'), true);
  assert.equal(await call('run_command', 'fswork role testeur'), false);
  assert.equal(await call('run_command', 'dir'), false);
  assert.equal(await call('run_command', 'fswork role build'), true);
  assert.equal(await call('run_command', 'fswork role codeur && dir'), true);
  assert.equal(sent.length, 2); // les changements de rôle ne sont jamais lancés sur le PC
  await post(CHAT + ID, { content: 'Suite', clientTools: ['read_file'] });
  assert.equal(await call('run_command', 'dir'), true);
});

test('le navigateur suit les droits et n\'atteint jamais le terminal du PC', async () => {
  const call = async (agent, command) => {
    const { sent, post } = load(agent);
    const answer = await (await post(IPC, { name: 'run_command', arguments: { command } })).json();
    assert.equal(sent.length, 0);
    return answer;
  };
  assert.equal((await call('plan', 'fswork browse help')).isError, true);
  assert.equal((await call('codeur', 'fswork browse help')).isError, true);
  assert.match((await call('build', 'fswork browse help')).output, /fswork browse open/);
  // Une commande ajoutée derrière ou une adresse de fichier ne fait qu'afficher l'aide.
  for (const command of ['read && dir', 'open file:///C:/', 'open https://a.fr & dir', 'click 1; dir']) {
    assert.match((await call('build', `fswork browse ${command}`)).output, /Commands:/);
  }
});

test('Build transmet la demande sans la changer', async () => {
  const { sent, post } = load('build');
  const call = { name: 'edit_file', arguments: { path: 'a', old_text: 'x', new_text: 'y' } };
  await post(IPC, call);
  assert.deepEqual(JSON.parse(sent[0].options.body), call);
});

test('la consigne est ajoutée une seule fois par conversation', async () => {
  const { sent, post } = load('build');
  const body = { content: 'Bonjour', clientTools: ['read_file'] };
  await post(CHAT + ID, body);
  await post(CHAT + ID, body);
  assert.match(JSON.parse(sent[0].options.body).content, /^Bonjour\n\n\(Mode Work, Build/);
  assert.equal(JSON.parse(sent[1].options.body).content, 'Bonjour');
});

test('les résultats d\'outils et le mode Chat restent intacts', async () => {
  const work = load('build');
  const results = { content: 'x', toolResults: [{ output: 'ok' }], clientTools: ['read_file'] };
  await work.post(CHAT + ID, results);
  assert.deepEqual(JSON.parse(work.sent[0].options.body), results);

  const chat = load(null);
  await chat.post(CHAT + ID, { content: 'Bonjour', clientTools: ['read_file'] });
  await chat.post(IPC, { name: 'write_file', arguments: {} });
  assert.equal(JSON.parse(chat.sent[0].options.body).content, 'Bonjour');
  assert.equal(chat.sent.length, 2);
});
