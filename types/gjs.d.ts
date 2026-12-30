// GNOME imports and globals as `any`, instead of installing the @girs type packages.
declare module 'gi://*';
declare module 'resource:///*';
declare var global: any;
declare var console: { log(...data: unknown[]): void; warn(...data: unknown[]): void; error(...data: unknown[]): void; debug(...data: unknown[]): void };
declare function log(message: unknown): void;
declare function logError(error: unknown, message?: string): void;
declare class TextDecoder { decode(bytes: Uint8Array): string }
