// Nucleo's icons, from vite.config.ts's plugin: an SVG, or null in a build without zero-private.
declare module "virtual:nucleo/*" {
  const svg: string | null;
  export default svg;
}
// Lucide's icons, as ui/icon.tsx names them: only those a Nucleo icon doesn't stand in for are real (vite.config.ts).
declare module "virtual:lucide" {
  export * from "lucide-react";
}
