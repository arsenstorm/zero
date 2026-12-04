// Nucleo's icons, from vite.config.ts's plugin: an SVG as [tag, attributes, ...children], or null in a build without
// zero-private.
type NucleoShape = [string, Record<string, string>, ...NucleoShape[]];
declare module "virtual:nucleo/*" {
  const svg: NucleoShape | null;
  export default svg;
}
// Lucide's icons, as ui/icon.tsx names them: only those a Nucleo icon doesn't stand in for are real (vite.config.ts).
declare module "virtual:lucide" {
  export * from "lucide-react";
}
