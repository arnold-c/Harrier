// The equipment the app shows (see equipment.ts): reactive, so pickers
// follow changes made in Settings → Equipment and by the bike
// maintenance link.

import { api, inTauri } from "../api/client";
import type { Equipment } from "../api/client";

export const equipment: { all: Equipment[] } = $state({ all: [] });

export async function restoreEquipment(): Promise<void> {
  if (inTauri()) equipment.all = await api.listEquipment();
}

export function equipmentName(id: number | null | undefined): string | null {
  if (id === null || id === undefined) return null;
  return equipment.all.find((e) => e.id === id)?.name ?? null;
}
