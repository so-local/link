"use client";

import type { ReactNode } from "react";
import { validateObserver } from "@link-flowers/shared";
import { BackgroundProvider } from "@link-flowers/browser/preferences";

async function locate() {
  const response = await fetch("/api/background/location", { cache: "no-store", signal: AbortSignal.timeout(10000) });
  if (response.status === 204) return;
  if (!response.ok) throw new Error("Star location metadata request failed");
  const value: unknown = await response.json();
  if (!value || typeof value !== "object") throw new Error("Invalid Approximate Location");
  const at = value as Record<string, unknown>;
  if (typeof at.latitude !== "number" || typeof at.longitude !== "number") throw new Error("Invalid Approximate Location");
  return validateObserver({ latitude: at.latitude, longitude: at.longitude });
}

export function SiteBackgroundProvider({ children }: { children: ReactNode }) {
  return <BackgroundProvider locate={locate}>{children}</BackgroundProvider>;
}
