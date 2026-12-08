import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { build, context } from "esbuild";

const watch = process.argv.includes("--watch");
const options = {
  entryPoints: ["src/overlays.jsx"],
  outfile: "vendor/overlays.js",
  bundle: true,
  format: "esm",
  jsx: "automatic",
  minify: true,
  external: ["../i18n.js"],
  logLevel: "info",
};

if (watch) {
  const overlays = await context(options);
  await overlays.watch();
  const tailwind = new URL("dist/index.mjs", import.meta.resolve("@tailwindcss/cli/package.json"));
  const css = spawn(process.execPath, [fileURLToPath(tailwind), "-i", "src/input.css", "-o", "tailwind.css", "--watch=always"], { stdio: "inherit" });
  css.once("exit", async (code) => {
    await overlays.dispose();
    process.exitCode = code ?? 1;
  });
} else {
  await build(options);
}
