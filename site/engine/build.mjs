// Builds the engine and puts it where the site reads it. Paths are shortened so the file
// doesn't carry the folder names of the PC that built it.
import { execFileSync } from 'node:child_process';
import { copyFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const engine = dirname(fileURLToPath(import.meta.url));
execFileSync('cargo', ['build', '--release', '--target', 'wasm32-wasip1'], {
  cwd: engine,
  stdio: 'inherit',
  env: { ...process.env, RUSTFLAGS: `--remap-path-prefix=${engine}=engine` },
});
copyFileSync(`${engine}/target/wasm32-wasip1/release/inkpill_web.wasm`, `${engine}/../src/engine/inkpill.wasm`);
