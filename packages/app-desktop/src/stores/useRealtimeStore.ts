import { create } from "zustand";
import type { RealtimePrefs, RealtimeStateSnapshot } from "../lib/tauri";

/** Quanto tempo o "digitando…" fica na tela sem um aviso novo. */
export const TYPING_TTL_MS = 5000;

export interface TypingEntry {
  username: string;
  /** Epoch ms em que o aviso expira. */
  until: number;
}

/**
 * Estado ao vivo das notificações e do chat do Alvanista: o retrato que o
 * Rust manda em `alvanista-realtime-state` (contadores, quem está online,
 * preferências dos avisos) mais o que só a tela sabe (quem está digitando,
 * qual conversa está aberta). Alimentado por `useAlvanistaRealtimeEvents`.
 */
interface RealtimeState {
  /** Já chegou um retrato do Rust (comando ou evento). */
  loaded: boolean;
  streamConnected: boolean;
  selfId: string | null;
  unreadNotifications: number;
  unreadMessages: number;
  onlineFriendIds: string[];
  prefs: RealtimePrefs;
  /** AlvaID de quem está digitando → até quando. */
  typing: Record<string, TypingEntry>;
  /** AlvaID da conversa aberta na tela de Mensagens (sem aviso dela). */
  openConversationId: string | null;
  applySnapshot: (s: RealtimeStateSnapshot) => void;
  setPrefs: (p: RealtimePrefs) => void;
  /** Ajuste otimista do contador do sino; o próximo retrato corrige. */
  setUnreadNotifications: (n: number) => void;
  setTyping: (userId: string, username: string) => void;
  clearTyping: (userId: string) => void;
  setOpenConversation: (id: string) => void;
  /** Só limpa se a aberta ainda for `id` (outra tela pode ter aberto outra). */
  clearOpenConversation: (id: string) => void;
  reset: () => void;
}

const DEFAULT_PREFS: RealtimePrefs = { toastsEnabled: true, toastsInGame: true };

const timers = new Map<string, ReturnType<typeof setTimeout>>();

function initial() {
  return {
    loaded: false,
    streamConnected: false,
    selfId: null,
    unreadNotifications: 0,
    unreadMessages: 0,
    onlineFriendIds: [] as string[],
    prefs: DEFAULT_PREFS,
    typing: {} as Record<string, TypingEntry>,
    openConversationId: null,
  };
}

export const useRealtimeStore = create<RealtimeState>((set, get) => ({
  ...initial(),
  applySnapshot: (s) =>
    set({
      loaded: true,
      streamConnected: s.streamConnected,
      selfId: s.selfId,
      unreadNotifications: Math.max(0, s.unreadNotifications),
      unreadMessages: Math.max(0, s.unreadMessages),
      onlineFriendIds: s.onlineFriendIds,
      prefs: s.prefs,
    }),
  setPrefs: (prefs) => set({ prefs }),
  setUnreadNotifications: (n) => set({ unreadNotifications: Math.max(0, n) }),
  setTyping: (userId, username) => {
    clearTimeout(timers.get(userId));
    timers.set(
      userId,
      setTimeout(() => get().clearTyping(userId), TYPING_TTL_MS),
    );
    set((st) => ({
      typing: { ...st.typing, [userId]: { username, until: Date.now() + TYPING_TTL_MS } },
    }));
  },
  clearTyping: (userId) => {
    clearTimeout(timers.get(userId));
    timers.delete(userId);
    set((st) => {
      if (!(userId in st.typing)) return st;
      const next = { ...st.typing };
      delete next[userId];
      return { typing: next };
    });
  },
  setOpenConversation: (id) => set({ openConversationId: id }),
  clearOpenConversation: (id) =>
    set((st) => (st.openConversationId === id ? { openConversationId: null } : st)),
  reset: () => {
    timers.forEach((t) => clearTimeout(t));
    timers.clear();
    set(initial());
  },
}));
