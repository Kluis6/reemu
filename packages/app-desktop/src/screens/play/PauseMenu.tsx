import {
  Badge,
  Button,
  Caption1,
  DrawerBody,
  DrawerFooter,
  DrawerHeader,
  DrawerHeaderTitle,
  OverlayDrawer,
  Tab,
  TabList,
  Tooltip,
  mergeClasses,
} from "@fluentui/react-components";
import {
  ArrowExitRegular,
  CameraRegular,
  DeleteRegular,
  FullScreenMaximizeRegular,
  FullScreenMinimizeRegular,
  HistoryRegular,
  PeopleRegular,
  PlayRegular,
  PlugDisconnectedRegular,
  SaveCopyRegular,
  SaveEditRegular,
  SaveRegular,
  TrophyRegular,
  WandRegular,
  WarningRegular,
} from "@fluentui/react-icons";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheatsPanel } from "../../components/CheatsPanel";
import { CloseButton } from "../../components/CloseButton";
import { GameAchievementsPanel } from "../../components/GameAchievementsPanel";
import { GameLogPanel } from "../../components/GameLogPanel";
import { LiveSeatsHostSection } from "../../components/LiveSeatsHostSection";
import { PauseVoiceSection } from "../../components/voice/PauseVoiceSection";
import { SaveStateThumb } from "../../components/SaveStateThumb";
import { SelectBlock } from "../../components/SettingBlock";
import { isUserPreset, useUserShaderPresets } from "../../components/UserShaderPresets";
import { LocalStateNote } from "../../components/sync/LocalStateNote";
import { RemoteStateList } from "../../components/sync/RemoteStateList";
import { useFullscreen } from "../../hooks/useFullscreen";
import { REEMU_TAB } from "../../hooks/useMenuNav";
import { focusFromNav, moveFocus } from "../../lib/focusNav";
import { formatPlayTime } from "../../lib/playTime";
import { errorToast, sysToast } from "../../lib/toast";
import { TOOLTIP_POSITION } from "../../lib/tooltip";
import {
  deleteSaveState,
  getControllerPorts,
  getDiskState,
  getRomShader,
  listSaveStates,
  loadSaveState,
  netplayCoreVerified,
  netplayLeave,
  netplaySetInputDelay,
  netplaySwapSides,
  saveState,
  setControllerPortDevice,
  setShader,
  switchDisk,
} from "../../lib/tauri";
import { useGamepadStore } from "../../stores/useGamepadStore";
import { selectInMatch, useNetplayStore } from "../../stores/useNetplayStore";
import { useToastStore } from "../../stores/useToastStore";
import { useModalButtonStyles } from "../../styles/buttons";
import { usePauseStyles } from "../../styles/xbox";

/**
 * Menu de pausa num drawer do Fluent à esquerda (pedido do usuário,
 * 2026-10-29; guia de uso do Drawer no Fluent 2: cabeçalho com título, corpo
 * que rola, rodapé com as ações; navegação à esquerda). O Esc NÃO fecha por
 * aqui: o backend já alterna o menu com ele (`commands/input.rs`) — fechar
 * pelos dois reabria. Clicar fora retoma o jogo, como o Continuar.
 */
export function PauseMenu({
  open,
  romId,
  coreId,
  onInviteGamer,
  onResume,
  onQuit,
}: {
  open: boolean;
  romId: string;
  coreId?: string;
  onInviteGamer?: () => void;
  onResume: () => void;
  onQuit: () => void;
}) {
  const { t, i18n } = useTranslation();
  const pause = usePauseStyles();
  const btn = useModalButtonStyles();
  const qc = useQueryClient();
  const push = useToastStore((s) => s.push);
  const padConnected = useGamepadStore((st) => st.devices.length > 0);
  const { on: fullscreen, toggle: toggleFullscreen } = useFullscreen();
  const netplayStatus = useNetplayStore((st) => st.status);
  const inMatch = useNetplayStore(selectInMatch);
  const verifiedCore = useQuery({
    queryKey: ["netplay-core-verified", coreId ?? ""],
    queryFn: () => netplayCoreVerified(coreId!),
    enabled: open && Boolean(coreId),
    staleTime: Infinity,
    retry: false,
  });

  // Abas só ícone, como o guia do Xbox (print do usuário, 2026-10-29); volta
  // pra 1ª a cada vez que o menu abre. Continuar, tela cheia e sair ficam fora
  // das abas, no rodapé do painel. LB/RB trocam (`REEMU_TAB`). Cheats só com
  // jogo da biblioteca (precisa do id).
  const tabs = useMemo(
    () => [
      {
        id: "states" as const,
        label: "play.tabStates" as const,
        icon: <SaveRegular />,
        locked: inMatch,
      },
      ...(romId
        ? [
            {
              id: "cheats" as const,
              label: "play.cheats" as const,
              icon: <WandRegular />,
              locked: inMatch,
            },
          ]
        : []),
      {
        id: "achievements" as const,
        label: "play.achievements" as const,
        icon: <TrophyRegular />,
        locked: false,
      },
      {
        id: "gamelog" as const,
        label: "play.gamelog" as const,
        icon: <CameraRegular />,
        locked: false,
      },
    ],
    [romId, inMatch],
  );
  type PauseTab = (typeof tabs)[number]["id"];
  const [tab, setTab] = useState<PauseTab>("states");
  // vaga numerada esperando a confirmação de "Substituir"
  const [confirmSlot, setConfirmSlot] = useState<number | null>(null);
  // ajuste no render quando o menu abre (react.dev, "Adjusting some state
  // when a prop changes"), sem efeito
  const [wasOpen, setWasOpen] = useState(open);
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) {
      setTab(inMatch ? "achievements" : "states");
      setConfirmSlot(null);
    }
  }
  if (inMatch && (tab === "states" || tab === "cheats")) {
    setTab("achievements");
  }

  const bodyRef = useRef<HTMLDivElement>(null);
  // Trocou de aba pelo atalho: o foco vai pro 1º item da aba nova, como no
  // Xbox (o clique na aba deixa o foco nela).
  const focusBody = useRef(false);
  useEffect(() => {
    if (!open) return;
    const onTab = (e: Event) => {
      const step = (e as CustomEvent<number>).detail;
      const ids = tabs.filter((x) => !x.locked).map((x) => x.id);
      if (ids.length === 0) return;
      setTab((cur) => {
        const idx = ids.indexOf(cur);
        return ids[((idx === -1 ? 0 : idx) + step + ids.length) % ids.length];
      });
      focusBody.current = true;
    };
    window.addEventListener(REEMU_TAB, onTab);
    return () => window.removeEventListener(REEMU_TAB, onTab);
  }, [open, tabs]);
  useEffect(() => {
    if (!focusBody.current) return;
    focusBody.current = false;
    const first = bodyRef.current?.querySelector<HTMLElement>(
      "button:not([disabled]), input:not([disabled])",
    );
    if (first) focusFromNav(first);
  }, [tab]);

  // A navegação pelo gamepad é global (`useMenuNav` no RootLayout). Aqui só
  // focamos o 1º item ao abrir, pra `confirm` ter alvo.
  useEffect(() => {
    if (!open) return;
    const raf = requestAnimationFrame(() => moveFocus("down"));
    return () => cancelAnimationFrame(raf);
  }, [open]);

  const quickSave = useMutation({
    mutationFn: () => saveState(romId, 0),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["save-states", romId] });
      push(sysToast(t("play.quickSaved"), "Success"));
    },
    onError: (e) => push(errorToast(e, "saveGameState")),
  });
  const quickLoad = useMutation({
    mutationFn: async () => {
      const list = await listSaveStates(romId);
      const quick = list.find((s) => s.slot === 0);
      if (!quick) throw new Error("nenhum QuickSave pra este jogo");
      await loadSaveState(quick.id);
    },
    onSuccess: () => push(sysToast(t("play.quickLoaded"), "Success")),
    onError: (e) => push(errorToast(e, "loadGameState")),
  });
  // Lista de save states — só busca com o menu aberto.
  const stateList = useQuery({
    queryKey: ["save-states", romId],
    queryFn: () => listSaveStates(romId),
    enabled: open && Boolean(romId),
    retry: false,
  });
  const loadAny = useMutation({
    mutationFn: (id: string) => loadSaveState(id),
    onSuccess: () => {
      push(sysToast(t("play.stateLoaded"), "Success"));
      onResume();
    },
    onError: (e) => push(errorToast(e, "loadGameState")),
  });
  // Vagas numeradas (Slot 1, 2…): o QuickSave é a vaga 0. "Slot novo" usa a
  // menor vaga livre a partir da 1; substituir uma vaga pede confirmação na
  // própria linha (o backend apaga o state que estava nela).
  const usedSlots = new Set((stateList.data ?? []).map((st) => st.slot));
  let nextSlot = 1;
  while (usedSlots.has(nextSlot)) nextSlot++;
  const saveSlot = useMutation({
    mutationFn: (slot: number) => saveState(romId, slot),
    onSuccess: (_, slot) => {
      setConfirmSlot(null);
      qc.invalidateQueries({ queryKey: ["save-states", romId] });
      push(sysToast(t("play.savedInSlot", { n: slot }), "Success"));
    },
    onError: (e) => push(errorToast(e, "saveGameState")),
  });
  // Ao pedir confirmação, o foco vai para o "Sim" da linha (controle).
  useEffect(() => {
    if (confirmSlot == null) return;
    const yes = bodyRef.current?.querySelector<HTMLElement>("[data-overwrite-yes]");
    if (yes) focusFromNav(yes);
  }, [confirmSlot]);
  const delState = useMutation({
    mutationFn: (id: string) => deleteSaveState(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["save-states", romId] }),
    onError: (e) => push(errorToast(e, "deleteSaveState")),
  });

  // Troca de disco (.m3u / jogos multidisco com SET_DISK_CONTROL_*).
  const diskState = useQuery({
    queryKey: ["disk-state"],
    queryFn: getDiskState,
    enabled: open && !inMatch,
    retry: false,
  });
  const changeDisk = useMutation({
    mutationFn: (index: number) => switchDisk(index),
    onSuccess: (next) => {
      qc.setQueryData(["disk-state"], next);
      push(sysToast(t("play.diskSwitched", { n: (next.currentIndex ?? 0) + 1 }), "Success"));
    },
    onError: (e) => push(errorToast(e, "switchDisk")),
  });

  // Subtipos de controle por porta (ex.: Dolphin Wii Wiimote / Classic Controller, PS1 DualShock).
  const controllerPorts = useQuery({
    queryKey: ["controller-ports"],
    queryFn: getControllerPorts,
    enabled: open && !inMatch,
    retry: false,
  });
  const changeControllerType = useMutation({
    mutationFn: ({ port, deviceId }: { port: number; deviceId: number; label: string }) =>
      setControllerPortDevice(port, deviceId),
    onSuccess: (_, vars) => {
      void qc.invalidateQueries({ queryKey: ["controller-ports"] });
      push(
        sysToast(
          t("play.controllerTypeChanged", { n: vars.port + 1, label: vars.label }),
          "Success",
        ),
      );
    },
    onError: (e) => push(errorToast(e, "setControllerType")),
  });

  // Escolha rápida de preset de shader salvo pelo usuário (sem editar parâmetros).
  const userPresets = useUserShaderPresets(open && Boolean(romId));
  const romShader = useQuery({
    queryKey: ["rom-shader", romId],
    queryFn: () => getRomShader(romId),
    enabled: open && Boolean(romId),
    retry: false,
  });
  const availableUserPresets = useMemo(
    () => (userPresets.data ?? []).filter((p) => p.baseAvailable),
    [userPresets.data],
  );
  const activeUserPresetValue = useMemo(() => {
    const atRom = romShader.data?.atRom;
    if (atRom && isUserPreset(atRom)) return atRom;
    if (!atRom) {
      const resolved = romShader.data?.sourcePath;
      if (resolved && isUserPreset(resolved)) return resolved;
      return "";
    }
    return "__custom__";
  }, [romShader.data]);
  const applyShaderPreset = useMutation({
    mutationFn: async (presetId: string) => {
      await setShader(presetId, "rom", romId);
      return presetId;
    },
    onSuccess: (presetId) => {
      for (const queryKey of [
        ["rom-shader"],
        ["shader-info"],
        ["shader-assignments"],
        ["shader-user-presets"],
      ]) {
        void qc.invalidateQueries({ queryKey });
      }
      const picked = availableUserPresets.find((p) => p.id === presetId);
      if (picked) {
        push(sysToast(t("play.shaderPresetApplied", { name: picked.name }), "Success"));
      }
    },
    onError: (e) => push(errorToast(e, "changeGameShader")),
  });

  const multiChoicePorts = useMemo(
    () => (controllerPorts.data ?? []).filter((p) => p.choices.length > 1),
    [controllerPorts.data],
  );

  return (
    <OverlayDrawer
      open={open}
      position="start"
      size="small"
      className={pause.drawer}
      data-pause-drawer=""
      aria-label={t("play.paused")}
      onOpenChange={(_, d) => {
        if (!d.open) onResume();
      }}
    >
      <DrawerHeader className={pause.header}>
        <div className={pause.tabsRow}>
          {/* nome do botão do controle, igual em todo idioma; sem controle não
              há atalho e a dica some */}
          {padConnected && (
            <kbd className={pause.shoulder} aria-hidden>
              LB
            </kbd>
          )}
          <TabList
            className={pause.tabs}
            size="large"
            aria-label={t("play.tabs")}
            selectedValue={tab}
            onTabSelect={(_, d) => {
              const next = d.value as PauseTab;
              if (inMatch && (next === "states" || next === "cheats")) return;
              setTab(next);
            }}
          >
            {tabs.map((x) => (
              <Tooltip
                positioning={TOOLTIP_POSITION}
                key={x.id}
                content={
                  x.locked ? t("netplay.pause.lockedDuringMatch") : t(x.label)
                }
                relationship="label"
              >
                <Tab
                  value={x.id}
                  icon={x.icon}
                  disabled={x.locked}
                  aria-label={t(x.label)}
                  title={
                    x.locked ? t("netplay.pause.lockedDuringMatch") : undefined
                  }
                />
              </Tooltip>
            ))}
          </TabList>
          {padConnected && (
            <kbd className={pause.shoulder} aria-hidden>
              RB
            </kbd>
          )}
        </div>
        <DrawerHeaderTitle
          heading={{ as: "h2", className: pause.title }}
          action={<CloseButton onClick={onResume} />}
        >
          {t(tabs.find((x) => x.id === tab)?.label ?? "play.tabStates")}
        </DrawerHeaderTitle>
      </DrawerHeader>

      <DrawerBody className={pause.drawerBody}>
        <div ref={bodyRef} className={pause.body} role="tabpanel" data-nav-group>
          <PauseVoiceSection partner={inMatch ? netplayStatus.peer : null} />

          {netplayStatus.phase === "running" && (
            <div>
              <Caption1>
                {t("netplay.pause.connection", {
                  path:
                    netplayStatus.path === "direct6"
                      ? t("netplay.pause.pathDirect6")
                      : netplayStatus.path === "direct4"
                        ? t("netplay.pause.pathDirect4")
                        : t("netplay.pause.pathRelay"),
                  rtt: netplayStatus.rttMs ?? 0,
                  rb: Number((netplayStatus.rollbackAvg ?? 0).toFixed(1)),
                })}
              </Caption1>
              <SelectBlock
                compact
                label={t("netplay.pause.inputDelay")}
                value={String(netplayStatus.inputDelay ?? 0)}
                options={[
                  { value: "0", label: t("netplay.lobby.inputDelayAuto") },
                  { value: "1", label: t("netplay.lobby.inputDelayFrames", { n: 1 }) },
                  { value: "2", label: t("netplay.lobby.inputDelayFrames", { n: 2 }) },
                  { value: "3", label: t("netplay.lobby.inputDelayFrames", { n: 3 }) },
                  { value: "4", label: t("netplay.lobby.inputDelayFrames", { n: 4 }) },
                ]}
                onChange={(v) => {
                  const frames = Number(v);
                    if (!Number.isNaN(frames)) {
                      void netplaySetInputDelay(frames).catch(() => {});
                    }
                  }}
                />
                {netplayStatus.swapSidesSupported && (
                  <Button
                    size="large"
                    appearance="subtle"
                    className={pause.item}
                    icon={<PeopleRegular />}
                    data-testid="netplay-swap-sides"
                    onClick={() => {
                      void netplaySwapSides().catch(() => {});
                    }}
                  >
                    {t("netplay.pause.swapSides", {
                      port: (netplayStatus.localPort ?? 0) + 1,
                    })}
                  </Button>
                )}
              </div>
            )}

          {!inMatch && <LiveSeatsHostSection open={open} />}

          {tab === "states" && !inMatch && (
            <>
              <Button
                size="large"
                appearance="subtle"
                className={pause.item}
                icon={<SaveRegular />}
                disabled={quickSave.isPending}
                onClick={() => quickSave.mutate()}
              >
                {t("play.quickSave")}
              </Button>
              <Button
                size="large"
                appearance="subtle"
                className={pause.item}
                icon={<HistoryRegular />}
                disabled={quickLoad.isPending}
                onClick={() => quickLoad.mutate()}
              >
                {t("play.quickLoad")}
              </Button>
              <Button
                size="large"
                appearance="subtle"
                className={pause.item}
                icon={<SaveCopyRegular />}
                disabled={saveSlot.isPending || !stateList.isSuccess}
                onClick={() => saveSlot.mutate(nextSlot)}
              >
                {t("play.saveNewSlot")}
              </Button>
              {((diskState.data?.numImages ?? 0) > 1 ||
                multiChoicePorts.length > 0 ||
                (Boolean(romId) && availableUserPresets.length > 0)) && (
                <div style={{ display: "flex", flexDirection: "column", rowGap: "8px" }}>
                  {(diskState.data?.numImages ?? 0) > 1 && diskState.data && (
                    <SelectBlock
                      compact
                      label={t("play.diskLabel")}
                      value={String(diskState.data.currentIndex ?? 0)}
                      disabled={changeDisk.isPending}
                      options={Array.from({ length: diskState.data.numImages }, (_, idx) => {
                        const rawLabel = diskState.data?.labels[idx]?.trim() ?? "";
                        return {
                          value: String(idx),
                          label: rawLabel
                            ? t("play.diskOptionNamed", { n: idx + 1, label: rawLabel })
                            : t("play.diskOption", { n: idx + 1 }),
                        };
                      })}
                      onChange={(val) => {
                        const nextIdx = Number(val);
                        if (nextIdx !== diskState.data?.currentIndex) {
                          changeDisk.mutate(nextIdx);
                        }
                      }}
                    />
                  )}
                  {multiChoicePorts.map((p) => (
                    <SelectBlock
                      key={p.port}
                      compact
                      label={t("play.controllerTypePort", { n: p.port + 1 })}
                      value={String(p.currentId)}
                      disabled={changeControllerType.isPending}
                      options={p.choices.map((c) => ({
                        value: String(c.id),
                        label: c.label,
                      }))}
                      onChange={(val) => {
                        const deviceId = Number(val);
                        const chosen = p.choices.find((c) => c.id === deviceId);
                        if (chosen && deviceId !== p.currentId) {
                          changeControllerType.mutate({
                            port: p.port,
                            deviceId,
                            label: chosen.label,
                          });
                        }
                      }}
                    />
                  ))}
                  {Boolean(romId) && availableUserPresets.length > 0 && (
                    <SelectBlock
                      compact
                      label={t("play.shaderPresetLabel")}
                      value={activeUserPresetValue}
                      disabled={applyShaderPreset.isPending}
                      options={[
                        ...(activeUserPresetValue === "__custom__"
                          ? [{ value: "__custom__", label: t("play.shaderPresetKeep") }]
                          : []),
                        { value: "", label: t("play.shaderPresetInherited") },
                        ...availableUserPresets.map((p) => ({ value: p.id, label: p.name })),
                      ]}
                      onChange={(val) => {
                        if (val === "__custom__" || val === activeUserPresetValue) return;
                        applyShaderPreset.mutate(val);
                      }}
                    />
                  )}
                </div>
              )}
              {(stateList.data?.length ?? 0) > 0 && (
                <div className={pause.states}>
                  {stateList.data!.map((st) => (
                    <div key={st.id} className={pause.stateRow}>
                      <SaveStateThumb stateId={st.id} hasThumbnail={st.hasThumbnail} />
                      <div className={pause.stateInfo}>
                        <span className={pause.stateLabel}>
                          {st.slot === 0
                            ? t("play.quickSave")
                            : st.slot != null
                              ? t("game.slot", { n: st.slot })
                              : t("game.auto")}
                          <br />
                          <span className={pause.stateDate}>
                            {new Date(st.createdAt * 1000).toLocaleString(i18n.language)}
                            {st.playTimeAtSave != null &&
                              t("game.playedFor", { time: formatPlayTime(st.playTimeAtSave) })}
                          </span>
                          {/* gravado com outra versão do core: avisa antes de carregar */}
                          {st.versionChanged && (
                            <>
                              <br />
                              <Badge appearance="tint" color="warning" icon={<WarningRegular />}>
                                {t("game.otherVersion")}
                              </Badge>
                            </>
                          )}
                          {/* por que este state não vai para a nuvem (sync ligado) */}
                          <LocalStateNote romId={romId} state={st} />
                        </span>
                        {st.slot != null && st.slot === confirmSlot ? (
                          // confirmação de "Substituir", na própria linha
                          <div
                            className={pause.stateActions}
                            role="group"
                            aria-label={t("play.overwriteAsk", { n: st.slot })}
                          >
                            <Button
                              appearance="primary"
                              icon={<SaveEditRegular />}
                              data-overwrite-yes
                              disabled={saveSlot.isPending}
                              onClick={() => saveSlot.mutate(confirmSlot)}
                            >
                              {t("play.overwriteYes")}
                            </Button>
                            <Button appearance="subtle" onClick={() => setConfirmSlot(null)}>
                              {t("common.cancel")}
                            </Button>
                          </div>
                        ) : (
                          <div className={pause.stateActions}>
                            <Button
                              appearance="subtle"
                              icon={<HistoryRegular />}
                              disabled={loadAny.isPending}
                              onClick={() => loadAny.mutate(st.id)}
                            >
                              {t("play.loadState")}
                            </Button>
                            <Button
                              appearance="subtle"
                              icon={<DeleteRegular />}
                              disabled={delState.isPending}
                              onClick={() => delState.mutate(st.id)}
                            >
                              {t("common.delete")}
                            </Button>
                            {st.slot != null && st.slot > 0 && (
                              <Button
                                appearance="subtle"
                                icon={<SaveEditRegular />}
                                disabled={saveSlot.isPending}
                                onClick={() => setConfirmSlot(st.slot)}
                              >
                                {t("play.overwrite")}
                              </Button>
                            )}
                          </div>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
              {/* states de outras máquinas: baixa e carrega no core aberto */}
              <RemoteStateList
                romId={romId}
                coreId={null}
                variant="pause"
                onDownloaded={async (saved) => {
                  qc.invalidateQueries({ queryKey: ["save-states", romId] });
                  await loadAny.mutateAsync(saved.id).catch(() => {});
                }}
              />
            </>
          )}

          {tab === "cheats" && !inMatch && romId && <CheatsPanel romId={romId} />}

          {tab === "achievements" && <GameAchievementsPanel romId={romId} compact />}

          {tab === "gamelog" && <GameLogPanel romId={romId} inGame />}
        </div>
      </DrawerBody>

      {/* Ações do jogo, só ícone, no pé do painel como a fileira de baixo do
          guia do Xbox; o nome vem no tooltip (Fluent 2: ícone sozinho pede
          rótulo acessível e tooltip). */}
      <DrawerFooter className={pause.footer}>
        {[
          { label: t("play.continue"), icon: <PlayRegular />, onClick: onResume },
          ...(netplayStatus.phase === "idle" &&
          onInviteGamer &&
          verifiedCore.data != null
            ? [
                {
                  label: t("netplay.pause.inviteGamer"),
                  icon: <PeopleRegular />,
                  onClick: onInviteGamer,
                },
              ]
            : []),
          ...(inMatch
            ? [
                // Host de partida marcada: sair encerra a partida para os
                // dois e fecha no Alvanista, então pergunta antes.
                netplayStatus.partyId && netplayStatus.role === "host"
                  ? {
                      label: t("netplay.pause.endParty"),
                      icon: <PlugDisconnectedRegular />,
                      onClick: () => {
                        if (window.confirm(t("netplay.pause.endPartyConfirm"))) {
                          void netplayLeave().catch(() => {});
                        }
                      },
                    }
                  : {
                      label: t("netplay.pause.leave"),
                      icon: <PlugDisconnectedRegular />,
                      onClick: () => void netplayLeave().catch(() => {}),
                    },
              ]
            : []),
          {
            label: fullscreen ? t("shell.exitFullscreen") : t("shell.fullscreen"),
            icon: fullscreen ? <FullScreenMinimizeRegular /> : <FullScreenMaximizeRegular />,
            onClick: () => void toggleFullscreen(),
          },
          { label: t("play.quit"), icon: <ArrowExitRegular />, onClick: onQuit },
        ].map((a) => (
          <Tooltip key={a.label} content={a.label} relationship="label" positioning="above">
            <Button
              size="large"
              aria-label={a.label}
              className={mergeClasses(pause.iconAction, btn.secondary)}
              icon={a.icon}
              onClick={a.onClick}
            />
          </Tooltip>
        ))}
      </DrawerFooter>
    </OverlayDrawer>
  );
}
