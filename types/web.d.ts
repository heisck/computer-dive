// What the classic scripts share through `window`, and what the window hosts inject.
interface Window {
  __DIVE_HOST__?: (json: string) => void;
  __TAURI__?: any;
  __dive?: any;
  dive: any;
  Motion: any;
  Hand: any;
  Ink: any;
  Widgets: any;
}
declare var __dive: any;
declare var __match: any;
declare var Motion: any;
declare var Widgets: any;
declare var Ink: any;
// Given to live.js by the core.
declare function __host(what: string, args: string): string;
