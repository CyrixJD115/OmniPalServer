/**
 * Shared prop types for the UI primitives.
 */
import type { Component, Snippet } from 'svelte';
import type { LucideIcon } from '@lucide/svelte';

/** One tab of a `Tabs` row. With `href` it is that route (sub-routes);
 *  without, it is `?<param>=<id>` on the current page. */
export interface TabItem<Id extends string = string> {
  id: Id;
  label: string;
  icon?: LucideIcon;
  /** Shown in brackets after the label; `null` hides it. */
  count?: number | null;
  href?: string;
}

/** A block of text with an icon, used by EmptyState and Callout. */
export type SnippetProps = { children?: Snippet };

/** Anything that accepts `class`, `size` and `strokeWidth` like a lucide icon. */
export type { LucideIcon, Component };

/** One log a `LogTail` can follow: a fixed file, or the newest in a folder. */
export interface LogSource {
  id: string;
  label: string;
  /** A fixed file, relative to the server folder. */
  path?: string;
  /** The newest file in this folder. */
  latestDir?: string;
  /** Shown when the file does not exist yet. */
  missing?: string;
  /** Shown under the picker while the source is selected. */
  note?: string;
}
