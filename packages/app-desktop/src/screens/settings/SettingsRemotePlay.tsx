import {
  Badge,
  Body1,
  Button,
  Caption1,
  Input,
  MessageBar,
  MessageBarBody,
  Select,
  Subtitle2,
  makeStyles,
  tokens,
} from "@fluentui/react-components";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { LoadingState } from "../../components/EmptyState";
import {
  BlockGroup,
  FieldBlock,
  SelectBlock,
  ToggleBlock,
} from "../../components/SettingBlock";
import { encodeQrMatrix, qrMatrixToSvgPath } from "../../lib/qrCode";
import {
  onRemotePlayStatus,
  remotePlayCastTo,
  remotePlayGeneratePin,
  remotePlayRevokeClient,
  remotePlayScanChromecasts,
  remotePlaySetGamepadPort,
  remotePlayStatus,
  remotePlayStopCast,
  remotePlayUpdateConfig,
  type RemoteEncoderPreference,
  type RemoteInputMode,
  type RemotePlayConfig,
  type RemotePlayStatus,
  type RemoteVideoResolution,
} from "../../lib/tauri";
import { sysToast } from "../../lib/toast";
import { useToastStore } from "../../stores/useToastStore";

const REMOTE_PLAY_KEY = ["remote-play", "status"] as const;

const useStyles = makeStyles({
  root: {
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalXXL,
  },
  row: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: tokens.spacingHorizontalM,
    flexWrap: "wrap",
  },
  mono: {
    fontFamily: tokens.fontFamilyMonospace,
    fontSize: tokens.fontSizeBase300,
    color: tokens.colorNeutralForeground1,
    overflowWrap: "anywhere",
  },
  pinCode: {
    fontFamily: tokens.fontFamilyMonospace,
    fontSize: tokens.fontSizeHero700,
    fontWeight: tokens.fontWeightBold,
    letterSpacing: "0.22em",
    color: tokens.colorBrandForeground1,
  },
  list: {
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalS,
    width: "100%",
  },
  item: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
    flexWrap: "wrap",
  },
  itemText: {
    display: "flex",
    flexDirection: "column",
    gap: "2px",
    minWidth: 0,
  },
  urlLeft: {
    display: "flex",
    alignItems: "center",
    gap: tokens.spacingHorizontalM,
    minWidth: 0,
    flex: 1,
  },
  qrBox: {
    width: "76px",
    height: "76px",
    flexShrink: 0,
    padding: "4px",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: "#ffffff",
    display: "flex",
    alignItems: "center",
    justifyContent: "center",
  },
  muted: {
    color: tokens.colorNeutralForeground3,
  },
  // Blocos curtos de um grupo dividem a linha inteira entre si. Ficam fora
  // da grade do grupo porque o bloco largo (1 / -1) ocupa todas as colunas
  // e impede o auto-fit de recolher as vazias.
  pair: {
    gridColumn: "1 / -1",
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(min(300px, 100%), 1fr))",
    gap: tokens.spacingHorizontalM,
  },
  actions: {
    display: "flex",
    alignItems: "center",
    gap: tokens.spacingHorizontalS,
    flexWrap: "wrap",
  },
});

function UrlQrBadge({ url, label }: { url: string; label: string }) {
  const s = useStyles();
  const svg = useMemo(() => {
    try {
      return qrMatrixToSvgPath(encodeQrMatrix(url), 2);
    } catch {
      return null;
    }
  }, [url]);

  if (!svg) return null;

  return (
    <div className={s.qrBox} role="img" aria-label={label}>
      <svg
        viewBox={`0 0 ${svg.viewBoxSize} ${svg.viewBoxSize}`}
        width="68"
        height="68"
        shapeRendering="crispEdges"
      >
        <rect width={svg.viewBoxSize} height={svg.viewBoxSize} fill="#ffffff" />
        <path d={svg.path} fill="#0e1015" />
      </svg>
    </div>
  );
}

export function SettingsRemotePlay() {
  const { t } = useTranslation();
  const s = useStyles();
  const pushToast = useToastStore((st) => st.push);
  const qc = useQueryClient();

  const reportError = (err: unknown) => {
    const msg = err instanceof Error ? err.message : String(err);
    pushToast(sysToast(msg, "Error"));
  };

  const { data: status, isLoading } = useQuery({
    queryKey: REMOTE_PLAY_KEY,
    queryFn: remotePlayStatus,
    refetchInterval: 4000,
  });

  const [hostNameDraft, setHostNameDraft] = useState<string | null>(null);
  const [castAppIdDraft, setCastAppIdDraft] = useState<string | null>(null);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void onRemotePlayStatus((next) => {
      qc.setQueryData<RemotePlayStatus>(REMOTE_PLAY_KEY, next);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [qc]);

  const updateMut = useMutation({
    mutationFn: (cfg: RemotePlayConfig) => remotePlayUpdateConfig(cfg),
    onSuccess: (next) => {
      qc.setQueryData(REMOTE_PLAY_KEY, next);
      pushToast(sysToast(t("remotePlay.savedToast"), "Success"));
    },
    onError: reportError,
  });

  const pinMut = useMutation({
    mutationFn: remotePlayGeneratePin,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: REMOTE_PLAY_KEY });
    },
    onError: reportError,
  });

  const revokeMut = useMutation({
    mutationFn: (id: string) => remotePlayRevokeClient(id),
    onSuccess: (next) => qc.setQueryData(REMOTE_PLAY_KEY, next),
    onError: reportError,
  });

  const portMut = useMutation({
    mutationFn: ({ gamepadId, port }: { gamepadId: string; port: number }) =>
      remotePlaySetGamepadPort(gamepadId, port),
    onSuccess: (next) => qc.setQueryData(REMOTE_PLAY_KEY, next),
    onError: reportError,
  });

  const scanMut = useMutation({
    mutationFn: remotePlayScanChromecasts,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: REMOTE_PLAY_KEY });
    },
    onError: reportError,
  });

  const castMut = useMutation({
    mutationFn: (deviceId: string) => remotePlayCastTo(deviceId),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: REMOTE_PLAY_KEY });
    },
    onError: reportError,
  });

  const stopCastMut = useMutation({
    mutationFn: remotePlayStopCast,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: REMOTE_PLAY_KEY });
    },
    onError: reportError,
  });

  if (isLoading || !status) {
    return <LoadingState />;
  }

  const cfg = status.config;
  const hostNameValue = hostNameDraft ?? cfg.hostName;
  const castAppIdValue = castAppIdDraft ?? cfg.castAppId;
  const pinQuery = status.activePin ? `?pin=${encodeURIComponent(status.activePin.code)}` : "";
  const tvQrUrl = `${status.tvUrl}${pinQuery}`;
  const gamepadQrUrl = `${status.gamepadUrl}${pinQuery}`;
  const qrCaption = status.activePin
    ? t("remotePlay.qrAutoPinHint", { code: status.activePin.code })
    : t("remotePlay.qrScanHint");

  const patchConfig = (patch: Partial<RemotePlayConfig>) => {
    updateMut.mutate({ ...cfg, ...patch });
  };

  const copyText = (value: string) => {
    void navigator.clipboard?.writeText(value).then(() => {
      pushToast(sysToast(t("remotePlay.copiedToast"), "Info"));
    });
  };

  return (
    <div className={s.root}>
      {/* 1. Host LAN */}
      <BlockGroup title={t("remotePlay.hostGroup")} fill>
        <div className={s.pair}>
          <ToggleBlock
            label={t("remotePlay.enableLabel")}
            description={t("remotePlay.enableDesc")}
            checked={cfg.enabled}
            busy={updateMut.isPending}
            onChange={(enabled) => patchConfig({ enabled })}
          />

          <FieldBlock>
            <div className={s.row}>
              <Body1>{t("remotePlay.hostNameLabel")}</Body1>
              <Badge color={status.running ? "success" : "subtle"} appearance="tint">
                {status.running
                  ? t("remotePlay.statusRunning", { ip: status.lanIp })
                  : t("remotePlay.statusStopped")}
              </Badge>
            </div>
            <div className={s.row}>
              <Input
                style={{ flex: 1, minWidth: "180px" }}
                value={hostNameValue}
                onChange={(_, d) => setHostNameDraft(d.value)}
              />
              <Button
                appearance="primary"
                disabled={updateMut.isPending || !hostNameValue.trim()}
                onClick={() => {
                  patchConfig({ hostName: hostNameValue.trim() });
                  setHostNameDraft(null);
                }}
              >
                {t("remotePlay.saveSettings")}
              </Button>
            </div>
          </FieldBlock>
        </div>

        <FieldBlock wide>
          <div className={s.list}>
            <div className={s.item}>
              <div className={s.urlLeft}>
                <UrlQrBadge url={tvQrUrl} label={t("remotePlay.tvUrlLabel")} />
                <div className={s.itemText}>
                  <Body1>{t("remotePlay.tvUrlLabel")}</Body1>
                  <span className={s.mono}>{status.tvUrl}</span>
                  <Caption1 className={s.muted}>{qrCaption}</Caption1>
                </div>
              </div>
              <Button onClick={() => copyText(tvQrUrl)}>{t("remotePlay.copyUrl")}</Button>
            </div>
            <div className={s.item}>
              <div className={s.urlLeft}>
                <UrlQrBadge url={gamepadQrUrl} label={t("remotePlay.gamepadUrlLabel")} />
                <div className={s.itemText}>
                  <Body1>{t("remotePlay.gamepadUrlLabel")}</Body1>
                  <span className={s.mono}>{status.gamepadUrl}</span>
                  <Caption1 className={s.muted}>{qrCaption}</Caption1>
                </div>
              </div>
              <Button onClick={() => copyText(gamepadQrUrl)}>{t("remotePlay.copyUrl")}</Button>
            </div>
          </div>
        </FieldBlock>
      </BlockGroup>

      {/* 2. Pareamento por PIN */}
      <BlockGroup title={t("remotePlay.pairingGroup")} fill>
        <FieldBlock wide>
          <div className={s.row}>
            <div className={s.itemText}>
              {status.activePin ? (
                <>
                  <span className={s.pinCode}>{status.activePin.code}</span>
                  <Caption1 className={s.muted}>
                    {t("remotePlay.pinActive", {
                      code: status.activePin.code,
                      seconds: status.activePin.remainingSecs,
                    })}
                  </Caption1>
                </>
              ) : (
                <Caption1 className={s.muted}>{t("remotePlay.pinHint")}</Caption1>
              )}
            </div>
            <Button
              appearance="primary"
              disabled={pinMut.isPending}
              onClick={() => pinMut.mutate()}
            >
              {t("remotePlay.generatePin")}
            </Button>
          </div>

          <Subtitle2 style={{ marginTop: tokens.spacingVerticalM }}>
            {t("remotePlay.pairedDevicesTitle")}
          </Subtitle2>
          {cfg.pairedClients.length === 0 ? (
            <Caption1 className={s.muted}>{t("remotePlay.noPairedDevices")}</Caption1>
          ) : (
            <div className={s.list}>
              {cfg.pairedClients.map((client) => (
                <div key={client.id} className={s.item}>
                  <div className={s.itemText}>
                    <Body1>{client.name}</Body1>
                    <Caption1 className={s.muted}>{client.kind}</Caption1>
                  </div>
                  <Button
                    disabled={revokeMut.isPending}
                    onClick={() => revokeMut.mutate(client.id)}
                  >
                    {t("remotePlay.revoke")}
                  </Button>
                </div>
              ))}
            </div>
          )}
        </FieldBlock>
      </BlockGroup>

      {/* 3. Google Chromecast e Google TV */}
      <BlockGroup title={t("remotePlay.chromecastGroup")} fill>
        <div className={s.pair}>
          <ToggleBlock
            label={t("remotePlay.chromecastEnable")}
            description={t("remotePlay.chromecastDesc")}
            checked={cfg.chromecastEnabled}
            busy={updateMut.isPending}
            onChange={(chromecastEnabled) => patchConfig({ chromecastEnabled })}
          />

          <FieldBlock>
            <Body1>{t("remotePlay.castAppIdLabel")}</Body1>
            <div className={s.row}>
              <Input
                style={{ flex: 1, minWidth: "180px" }}
                placeholder={t("remotePlay.castAppIdPlaceholder")}
                value={castAppIdValue}
                onChange={(_, d) => setCastAppIdDraft(d.value)}
              />
              <Button
                disabled={updateMut.isPending}
                onClick={() => {
                  patchConfig({ castAppId: castAppIdValue.trim() });
                  setCastAppIdDraft(null);
                }}
              >
                {t("remotePlay.saveSettings")}
              </Button>
            </div>
            <Caption1 className={s.muted}>{t("remotePlay.castAppIdHint")}</Caption1>
          </FieldBlock>
        </div>

        <FieldBlock wide>
          <div className={s.row}>
            <div className={s.actions}>
              <Button
                appearance="primary"
                disabled={scanMut.isPending || !cfg.chromecastEnabled}
                onClick={() => scanMut.mutate()}
              >
                {scanMut.isPending ? t("remotePlay.scanning") : t("remotePlay.scanChromecasts")}
              </Button>
              {status.activeCast && (
                <Button
                  disabled={stopCastMut.isPending}
                  onClick={() => stopCastMut.mutate()}
                >
                  {t("remotePlay.stopCastButton")}
                </Button>
              )}
            </div>
            {status.activeCast && (
              <Badge color="brand" appearance="tint">
                {t("remotePlay.castingTo", { name: status.activeCast.deviceName })}
              </Badge>
            )}
          </div>

          {status.discoveredChromecasts.length === 0 ? (
            <Caption1 className={s.muted}>{t("remotePlay.noChromecasts")}</Caption1>
          ) : (
            <div className={s.list}>
              {status.discoveredChromecasts.map((dev) => {
                const isCastingHere = status.activeCast?.deviceId === dev.id;
                return (
                  <div key={dev.id} className={s.item}>
                    <div className={s.itemText}>
                      <Body1>{dev.name}</Body1>
                      <Caption1 className={s.muted}>
                        {dev.model} · {dev.host}:{dev.port}
                      </Caption1>
                    </div>
                    {isCastingHere ? (
                      <Button
                        disabled={stopCastMut.isPending}
                        onClick={() => stopCastMut.mutate()}
                      >
                        {t("remotePlay.stopCastButton")}
                      </Button>
                    ) : (
                      <Button
                        appearance="primary"
                        disabled={castMut.isPending}
                        onClick={() => castMut.mutate(dev.id)}
                      >
                        {t("remotePlay.castButton")}
                      </Button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </FieldBlock>
      </BlockGroup>

      {/* 4. Apple TV (Moonlight) */}
      <BlockGroup title={t("remotePlay.appleTvGroup")} fill>
        <div className={s.pair}>
          <ToggleBlock
            label={t("remotePlay.moonlightEnable")}
            description={t("remotePlay.moonlightDesc", {
              http: cfg.moonlightHttpPort,
              https: cfg.moonlightHttpsPort,
              rtsp: cfg.moonlightRtspPort,
            })}
            checked={cfg.moonlightEnabled}
            busy={updateMut.isPending}
            onChange={(moonlightEnabled) => patchConfig({ moonlightEnabled })}
          />
        </div>

        <FieldBlock wide>
          <MessageBar intent="info">
            <MessageBarBody>
              {t("remotePlay.appleTvHint", { host: cfg.hostName })}
            </MessageBarBody>
          </MessageBar>
        </FieldBlock>
      </BlockGroup>

      {/* 5. LG webOS TV (App .ipk) */}
      <BlockGroup title={t("remotePlay.webosGroup")}>
        <FieldBlock wide>
          <MessageBar intent="info">
            <MessageBarBody>
              {t("remotePlay.webosHint", { ip: status.lanIp, port: cfg.lanPort })}
            </MessageBarBody>
          </MessageBar>
        </FieldBlock>
      </BlockGroup>

      {/* 6. Gamepad Bluetooth e Wi-Fi */}
      <BlockGroup title={t("remotePlay.inputGroup")} fill>
        <div className={s.pair}>
          <SelectBlock
            label={t("remotePlay.inputModeLabel")}
            value={cfg.inputMode}
            options={[
              { value: "hybrid", label: t("remotePlay.inputModes.hybrid") },
              { value: "pc_only", label: t("remotePlay.inputModes.pc_only") },
              { value: "remote_only", label: t("remotePlay.inputModes.remote_only") },
            ]}
            onChange={(val) => patchConfig({ inputMode: val as RemoteInputMode })}
          />

          <ToggleBlock
            label={t("remotePlay.reservePcPlayer1Label")}
            description={t("remotePlay.reservePcPlayer1Desc")}
            checked={Boolean(cfg.reservePcPlayer1)}
            busy={updateMut.isPending || cfg.inputMode === "pc_only"}
            onChange={(reservePcPlayer1) => patchConfig({ reservePcPlayer1 })}
          />
        </div>

        <FieldBlock wide>
          <Subtitle2>{t("remotePlay.connectedPadsTitle")}</Subtitle2>
          {status.remoteGamepads.length === 0 ? (
            <Caption1 className={s.muted}>{t("remotePlay.noConnectedPads")}</Caption1>
          ) : (
            <div className={s.list}>
              {status.remoteGamepads.map((pad) => (
                <div key={pad.id} className={s.item}>
                  <div className={s.itemText}>
                    <Body1>{pad.name}</Body1>
                    <Caption1 className={s.muted}>{pad.peerIp}</Caption1>
                  </div>
                  <Select
                    aria-label={t("remotePlay.padPortAria", { name: pad.name })}
                    value={String(pad.port)}
                    disabled={portMut.isPending}
                    onChange={(_, data) =>
                      portMut.mutate({ gamepadId: pad.id, port: Number(data.value) })
                    }
                  >
                    {[0, 1, 2, 3].map((portIdx) => (
                      <option key={portIdx} value={String(portIdx)}>
                        {t("remotePlay.padPort", { port: portIdx + 1 })}
                      </option>
                    ))}
                  </Select>
                </div>
              ))}
            </div>
          )}
        </FieldBlock>
      </BlockGroup>

      {/* 7. Qualidade de vídeo */}
      <BlockGroup title={t("remotePlay.qualityGroup")} fill>
        <SelectBlock
          label={t("remotePlay.resolutionLabel")}
          value={cfg.resolution}
          options={[
            { value: "p720", label: t("remotePlay.resolutions.p720") },
            { value: "p1080", label: t("remotePlay.resolutions.p1080") },
          ]}
          onChange={(val) => patchConfig({ resolution: val as RemoteVideoResolution })}
        />

        <SelectBlock
          label={t("remotePlay.fpsLabel")}
          value={String(cfg.targetFps)}
          options={[
            { value: "30", label: t("remotePlay.fpsOption", { fps: 30 }) },
            { value: "60", label: t("remotePlay.fpsOption", { fps: 60 }) },
          ]}
          onChange={(val) => patchConfig({ targetFps: Number(val) })}
        />

        <SelectBlock
          label={t("remotePlay.encoderLabel")}
          value={cfg.encoder}
          options={[
            { value: "auto", label: t("remotePlay.encoders.auto") },
            { value: "nvenc", label: t("remotePlay.encoders.nvenc") },
            { value: "amf", label: t("remotePlay.encoders.amf") },
            { value: "qsv", label: t("remotePlay.encoders.qsv") },
            { value: "vaapi", label: t("remotePlay.encoders.vaapi") },
            { value: "software", label: t("remotePlay.encoders.software") },
          ]}
          onChange={(val) => patchConfig({ encoder: val as RemoteEncoderPreference })}
        />
      </BlockGroup>
    </div>
  );
}
