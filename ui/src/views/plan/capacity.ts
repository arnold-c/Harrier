// The capacity the Plan tab's forecasts show, shared by its pages so the
// adaptive plan and a manual plan compare like for like.

import { writable, type Writable } from "svelte/store";

export const selectedCapacity: Writable<string> = writable("bike_cp_curve");
