// Types for runtime.js, which stays plain JavaScript because its source is
// also loaded into chart frames.

import type { AnyChart, JSONSchema } from "../charts/types";

export const FIELD_COLOURS: readonly string[];
export const D3_TOKEN: string;
export function fieldLabel(key: string): string;
export function fieldColour(key: string): string;
export function settingsSchema(
  settings?: Record<string, unknown>,
  hints?: Record<string, { title?: string; enum?: (string | number)[]; enumTitles?: string[]; format?: "colour" }>,
  groups?: Record<string, string[]>,
): JSONSchema;
export function sameRequests(a: unknown, b: unknown): boolean;
export function rebaseConfig(config: Record<string, unknown>, oldDefaults: Record<string, unknown>, newDefaults: Record<string, unknown>): Record<string, unknown>;
export function errorLocation(err: unknown, files: [string, string][]): { file: string; line: number; column: number } | null;
export function d3Module(d3: Record<string, unknown>): string;
export function linkModules(modules: { token: string; path: string; source: string }[], makeUrl: (source: string) => string, linked?: Record<string, string>): [string, string][];
export function groupKeys(value: unknown): string[];
export type Paint = { colour?: string; stream?: string; low?: string; high?: string };
export function paintValue(value: unknown): Paint;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function makeHelpers(labels?: Record<string, string>, colours?: Record<string, string>): Record<string, (...args: any[]) => any>;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function fromScript(script: any, h: unknown): AnyChart;
