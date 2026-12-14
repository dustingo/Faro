// Cargo workspace version owns the release version. Use --write after bumping it.
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
const base = new URL("../", import.meta.url);
const cargo = readFileSync(new URL("Cargo.toml",base),"utf8");
const version = cargo.match(/\[workspace\.package\][\s\S]*?^version = "([^"]+)"/m)?.[1];
if (!version) throw new Error("Missing Cargo workspace version");
for(const name of ["package.json","package-lock.json","src-tauri/tauri.conf.json"]){
  const path = fileURLToPath(new URL("apps/gui/"+name,base));
  const file = JSON.parse(readFileSync(path,"utf8"));
  const packages = name==="package-lock.json" ? [file,file.packages[""]] : [file];
  if(packages.every(pkg=>pkg.version===version)) continue;
  if(!process.argv.includes("--write")) throw new Error(name+" differs from workspace version "+version);
  for(const pkg of packages) pkg.version=version;
  writeFileSync(path,JSON.stringify(file,null,2)+"\n");
}
console.log("Faro "+version);
