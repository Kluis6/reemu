import { makeStyles, mergeClasses, tokens } from "@fluentui/react-components";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { BlockGroup, SelectBlock, ToggleBlock } from "../../components/SettingBlock";
import { getNavLoop, setNavLoop } from "../../lib/focusNav";
import { isHighContrast, setHighContrast } from "../../lib/highContrast";
import { getNavAcceleration, setNavAcceleration } from "../../lib/tauri";
import { errorToast } from "../../lib/toast";
import { getReduceMotion, setReduceMotion } from "../../lib/uiPrefs";
import { getUiScale, setUiScale, UI_SCALES } from "../../lib/uiScale";
import { useThemeStore } from "../../stores/useThemeStore";
import { useToastStore } from "../../stores/useToastStore";

const useStyles = makeStyles({
  root: {
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalXXL,
    maxWidth: "1120px",
  },
});

/**
 * Acessibilidade, numa categoria própria como no Windows 11 e no Xbox, com os
 * grupos do Windows 11 (Visão, Audição, Interação; aqui ainda sem Audição).
 * Cada opção segue uma Xbox Accessibility Guideline:
 * - Visão: tamanho da interface (XAG 101, texto redimensionável), alto
 *   contraste (XAG 102) e reduzir movimento (XAG 117; no Windows, "efeitos
 *   visuais" fica em Visão);
 * - Interação: volta ao início nas listas (XAG 112) e aceleração do direcional.
 * O tamanho da interface e "Reduzir movimento" ficavam em Sistema › Opções.
 */
export function SettingsAccessibility() {
  return <AccessibilityOptions />;
}

/**
 * As opções de Acessibilidade, sem a página em volta: a categoria das
 * Configurações e o passo do onboarding usam as mesmas (XAG 112: configurar
 * a acessibilidade logo na primeira abertura). Cada mudança vale na hora.
 */
export function AccessibilityOptions({ className }: { className?: string }) {
  const { t } = useTranslation();
  const s = useStyles();
  const push = useToastStore((st) => st.push);
  const highContrast = useThemeStore((st) => isHighContrast(st.selection));
  const [uiScale, setUiScaleState] = useState(getUiScale);
  const [reduceMotion, setReduceMotionState] = useState(getReduceMotion);
  const [navLoop, setNavLoopState] = useState(getNavLoop);
  const qc = useQueryClient();
  const acceleration = useQuery({
    queryKey: ["nav-acceleration"],
    queryFn: getNavAcceleration,
    retry: false,
  });
  const saveAcceleration = useMutation({
    mutationFn: setNavAcceleration,
    onSuccess: (_, enabled) => qc.setQueryData(["nav-acceleration"], enabled),
    onError: (e) => push(errorToast(e, "saveSystemSettings")),
  });

  return (
    <div className={mergeClasses(s.root, className)}>
      <BlockGroup title={t("accessibility.vision")}>
        <SelectBlock
          label={t("appearance.uiScale.title")}
          description={t("appearance.uiScale.description")}
          value={String(uiScale)}
          options={UI_SCALES.map((o) => ({
            value: String(o.value),
            label: `${t(o.label)} (${Math.round(o.value * 100)}%)`,
          }))}
          onChange={(value) => {
            const v = Number(value);
            setUiScaleState(v);
            setUiScale(v).catch((e) => push(errorToast(e, "changeUiScale")));
          }}
        />
        <ToggleBlock
          label={t("accessibility.highContrast")}
          description={t("accessibility.highContrastHint")}
          checked={highContrast}
          onChange={setHighContrast}
        />
        <ToggleBlock
          label={t("system.reduceMotion")}
          description={t("system.reduceMotionHint")}
          checked={reduceMotion}
          onChange={(on) => {
            setReduceMotionState(on);
            setReduceMotion(on);
          }}
        />
      </BlockGroup>

      <BlockGroup title={t("accessibility.interaction")}>
        <ToggleBlock
          label={t("accessibility.navLoop")}
          description={t("accessibility.navLoopHint")}
          checked={navLoop}
          onChange={(on) => {
            setNavLoopState(on);
            setNavLoop(on);
          }}
        />
        <ToggleBlock
          label={t("accessibility.navAcceleration")}
          description={t("accessibility.navAccelerationHint")}
          checked={saveAcceleration.isPending ? saveAcceleration.variables : !!acceleration.data}
          disabled={acceleration.data === undefined}
          busy={saveAcceleration.isPending}
          onChange={(enabled) => {
            if (!saveAcceleration.isPending) saveAcceleration.mutate(enabled);
          }}
        />
      </BlockGroup>
    </div>
  );
}
