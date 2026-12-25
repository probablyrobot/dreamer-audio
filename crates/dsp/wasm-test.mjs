// Runs a test program built for wasm32-unknown-unknown: cargo's runner for
// that target (.cargo/config.toml). The program is Rust's own test
// harness. On this target it has nothing to print with, so all it can say
// is whether every test passed: it returns 0, or it stops where one
// failed. Run the same tests natively to read why.
import { readFile } from "node:fs/promises";

const [file, ...rest] = process.argv.slice(2);
const module = await WebAssembly.compile(await readFile(file));
const wanted = WebAssembly.Module.imports(module);
if (wanted.length > 0) {
  // The crate must stand alone: a page gives it nothing either.
  console.error(`${file} imports ${wanted.map((i) => `${i.module}.${i.name}`).join(", ")}`);
  process.exit(1);
}
const { exports } = await WebAssembly.instantiate(module, {});
if (rest.length > 0) {
  console.error(`note: ${rest.join(" ")} is not passed on; every test runs`);
}
let code;
try {
  code = exports.main(0, 0);
} catch (error) {
  console.error(`a test failed under WebAssembly (${error.message}); run it natively to read why`);
  process.exit(101);
}
if (code !== 0) {
  console.error(`the tests ended with ${code}`);
  process.exit(code || 1);
}
console.log("every test passed under WebAssembly");
