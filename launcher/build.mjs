import * as esbuild from "esbuild";
import { cpSync, mkdirSync } from "node:fs";

mkdirSync("dist", { recursive: true });
cpSync("ui/index.html", "dist/index.html");
cpSync("ui/styles.css", "dist/styles.css");
cpSync("../apps/tzvi/tzvi.ico", "dist/tzvi.ico");
await esbuild.build({
  entryPoints: ["src/main.ts"],
  bundle: true,
  outfile: "dist/app.js",
  format: "iife",
  target: "es2022",
  platform: "browser",
});
