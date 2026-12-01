// Nucleo's icons, from vite.config.ts's plugin: an SVG, or null in a build without zero-private.
declare module "virtual:nucleo/*" {
  const svg: string | null;
  export default svg;
}
