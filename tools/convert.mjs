// La page interdit le WebAssembly : le module Rust est converti en JavaScript ordinaire.
//   node convert.mjs strip entree.wasm sortie.wasm   avant wasm-bindgen
//   node convert.mjs js    entree.wasm sortie.js     après wasm-bindgen
import { readFileSync, writeFileSync } from 'node:fs';

const [mode, input, output] = process.argv.slice(2);
const bytes = readFileSync(input);

/** Retire la section qui annonce les options récentes, sinon wasm-bindgen s'en sert. */
function strip() {
  const keep = [bytes.subarray(0, 8)];
  for (let at = 8; at < bytes.length; ) {
    const start = at;
    const id = bytes[at++];
    const leb = () => {
      let value = 0;
      for (let shift = 0; ; shift += 7) {
        const b = bytes[at++];
 value += (b & 127) * 2 ** shift;
 if (b < 128) return value;
      }
    };
    const size = leb();
    const end = at + size;
    const length = id === 0 ? leb() : 0;
    const name = id === 0 ? bytes.toString('utf8', at, at + length) : '';
    if (name !== 'target_features') keep.push(bytes.subarray(start, end));
    at = end;
  }
  writeFileSync(output, Buffer.concat(keep));
}

async function toJs() {
  const { default: binaryen } = await import('binaryen');
  const module = binaryen.readBinary(bytes);
  const F = binaryen.Features;
  // Options utilisées par Rust, sans celles que la conversion ne connaît pas.
  module.setFeatures(
    F.MutableGlobals | F.BulkMemory | (F.BulkMemoryOpt ?? 0) | F.SignExt | F.NontrappingFPToInt,
  );
  binaryen.setDebugInfo(false);
  binaryen.setOptimizeLevel(2);
  binaryen.setShrinkLevel(1);
  module.runPasses(['llvm-nontrapping-fptoint-lowering', 'signext-lowering']);
  // Sans cette ligne, l'optimiseur remettrait les instructions qu'on vient de retirer.
  module.setFeatures(F.MutableGlobals | F.BulkMemory | (F.BulkMemoryOpt ?? 0));
  module.optimize();
  // Une mémoire agrandie invalide l'ancienne, comme en WebAssembly : le chargeur s'y fie.
  const grow = 'buffer = newBuffer;';
  const raw = module.emitAsmjs();
  if (!raw.includes(grow)) throw new Error('agrandissement de la mémoire introuvable');
  const code = raw.replace(grow, `buffer.transfer(0);\n  ${grow}`);
  const lines = code.split('\n');
  // Module ES transformé en simple fonction : (imports) => exports.
  const body = lines.filter((l) => !/^\s*(import|export)\b/.test(l)).join('\n');
  const result = [...body.matchAll(/^var (\w+) = asmFunc\(/gm)].pop()?.[1];
  if (!result) throw new Error('forme inattendue du JavaScript produit');
  const names = [...new Set(lines.flatMap((l) => l.match(/^import \* as (\w+) from/)?.[1] ?? []))];
  const unknown = lines.filter((l) => /^\s*import\b/.test(l) && !/^import \* as wbg from 'wbg'/.test(l.trim()));
  if (unknown.length) console.log('imports :', unknown, names);
  writeFileSync(output, `function fsPlusModule(wbg) {\n${body}\nreturn ${result};\n}\n`);
}

await (mode === 'strip' ? strip() : toJs());
