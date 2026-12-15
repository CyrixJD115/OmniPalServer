/**
 * Context shared by the pages of the PalDefender section: the overview its
 * layout loads once, so every page (and the header) reads the same answer.
 */
import type { Writable } from 'svelte/store';
import type { PdOverview } from './api';

export const OVERVIEW_KEY = Symbol('paldefender.overview');
export type OverviewStore = Writable<PdOverview | null>;
