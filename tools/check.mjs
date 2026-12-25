// Contrôle de la conversion : mêmes résultats en WebAssembly et en JavaScript,
// et ancienne mémoire invalidée quand elle s'agrandit (sinon les textes arrivent vides).
import { readFileSync } from 'node:fs';

const [wasm, js] = process.argv.slice(2);
const expected = (await WebAssembly.instantiate(readFileSync(wasm), {})).instance.exports;
const actual = new Function(`${readFileSync(js, 'utf8')}\nreturn fsPlusModule({});`)();
const before = actual.memory.buffer;

const wrong = [];
for (let i = 0; i <= 12; i++) {
  if (expected.check(i) >>> 0 !== actual.check(i) >>> 0) wrong.push(`calcul ${i}`);
}
if (actual.memory.buffer === before) wrong.push('la mémoire aurait dû grandir');
if (before.byteLength !== 0) wrong.push('ancienne mémoire encore lisible');
console.log(wrong.length ? `ECHEC de la conversion : ${wrong.join(', ')}` : 'conversion contrôlée');
process.exit(wrong.length ? 1 : 0);
