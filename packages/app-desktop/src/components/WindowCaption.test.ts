import { describe, expect, it } from "vitest";
import { captionVisible, dragLeft } from "./WindowCaption";
import { RAIL_W } from "../styles/metrics";

const base = {
  windows: true,
  fullscreen: false,
  pathname: "/",
  menuOpen: false,
};

describe("WindowCaption", () => {
  it("só no Windows e fora da tela cheia", () => {
    expect(captionVisible(base)).toBe(true);
    expect(captionVisible({ ...base, windows: false })).toBe(false);
    expect(captionVisible({ ...base, fullscreen: true })).toBe(false);
  });

  it("no jogo, só com o menu de pausa aberto", () => {
    const play = { ...base, pathname: "/play/r1" };
    expect(captionVisible(play)).toBe(false);
    expect(captionVisible({ ...play, menuOpen: true })).toBe(true);
    expect(captionVisible({ ...play, menuOpen: true, fullscreen: true })).toBe(
      false,
    );
  });

  it("a faixa de arraste começa depois da barra lateral, onde há uma", () => {
    expect(dragLeft("/")).toBe(RAIL_W);
    expect(dragLeft("/settings/perfil")).toBe(RAIL_W);
    expect(dragLeft("/play/r1")).toBe(0);
    expect(dragLeft("/onboarding")).toBe(0);
  });
});
