import { create } from "zustand";

export type ViewId = "send" | "receive" | "settings";

interface AppState {
  view: ViewId;
  setView: (v: ViewId) => void;
}

export const useAppStore = create<AppState>((set) => ({
  view: "send",
  setView: (view) => set({ view }),
}));
