import {
  Body1,
  CounterBadge,
  Subtitle2,
  makeStyles,
  tokens,
} from "@fluentui/react-components";
import type { ReactElement } from "react";
import { useTranslation } from "react-i18next";
import { Link, useResolvedPath } from "react-router-dom";
import { ProfileAvatar } from "../../components/ProfileAvatar";
import { useEffectiveProfile } from "../../hooks/useEffectiveProfile";
import { useSettingsBadges } from "../../hooks/useSettingsBadges";
import { PersonRegular } from "@fluentui/react-icons";
import {
  SETTINGS_GROUPS,
  SETTINGS_SECTIONS,
  hubGroup,
  type SettingsGroup,
} from "../../layouts/settingsSections";

// Folga pro anel de foco (3 de vão + 3 de traço) e o brilho de fora (~12)
// não serem cortados pela borda da grade, que rola se a tela for baixa
// demais.
const RING = 20;
const GRID_GAP = tokens.spacingHorizontalS;

function cardRowHeight(columns: number): string {
  const rows = Math.ceil(SETTINGS_GROUPS.length / columns);
  return `clamp(72px, calc((100% - ${GRID_GAP} * ${rows - 1}) / ${rows}), 104px)`;
}

const cardIn = {
  from: { opacity: 0, transform: "translateY(12px) scale(0.98)" },
  to: { opacity: 1, transform: "none" },
};

const useStyles = makeStyles({
  // A altura usa o número de linhas da página inicial em todas as grades.
  // Em janelas baixas, a grade rola quando os cards chegam ao mínimo.
  grid: {
    flexGrow: 1,
    minHeight: 0,
    display: "grid",
    gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
    gridAutoRows: cardRowHeight(2),
    alignContent: "start",
    gap: GRID_GAP,
    overflowY: "auto",
    scrollbarWidth: "none",
    padding: `${RING}px`,
    margin: `-${RING}px`,
    // A margem negativa não pode ultrapassar a folga do painel compacto.
    "@media (max-width: 760px), (max-height: 500px)": {
      margin: "-12px",
      padding: "12px",
      gridAutoRows: "auto",
    },
    "@media (max-width: 640px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
  // `<a>`: ganha o anel de foco global do app (controle/teclado). Card
  // clicável do Fluent 2 em layout horizontal: ícone à esquerda, nome e
  // descrição ao lado, a superfície inteira navega; hover e pressionado
  // mudam o fundo.
  card: {
    display: "flex",
    flexDirection: "row",
    alignItems: "center",
    gap: tokens.spacingHorizontalL,
    minWidth: 0,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalXL}`,
    boxSizing: "border-box",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground2,
    // Sem sombra (pedido do usuário, como os cards do modo XBOX): o card se
    // destaca da página só pela cor; hover/pressionado mudam o fundo.
    color: tokens.colorNeutralForeground1,
    textDecorationLine: "none",
    // visível: o brilho do foco (`::before`, index.css) fica fora do card;
    // o texto corta com reticências nele mesmo
    position: "relative",
    overflow: "visible",
    transitionProperty: "background-color",
    transitionDuration: tokens.durationFaster,
    transitionTimingFunction: tokens.curveEasyEase,
    // No foco só o anel (index.css): o fundo não muda — no tema claro o
    // `Background2Hover` escurecia o card focado (print do usuário,
    // 2026-10-29). O hover continua mudando o fundo.
    ":hover": {
      backgroundColor: tokens.colorNeutralBackground2Hover,
    },
    ":active": {
      backgroundColor: tokens.colorNeutralBackground2Pressed,
    },
    // entrada em cascata (o atraso vem do índice, no `style`)
    animationName: cardIn,
    animationDuration: tokens.durationSlower,
    animationTimingFunction: tokens.curveDecelerateMid,
    // `backwards`: ver o comentário em RouteTransition (ClearType no WebView2)
    animationFillMode: "backwards",
    "@media (prefers-reduced-motion: reduce)": { animationName: "none" },
  },
  // Ícone de traço, na cor do texto, como no Xbox; mesma largura em todos
  // os cards para os nomes ficarem alinhados na coluna.
  icon: {
    flexShrink: 0,
    width: "32px",
    display: "flex",
    justifyContent: "center",
    fontSize: "32px",
    lineHeight: 0,
    color: tokens.colorNeutralForeground1,
  },
  text: {
    display: "flex",
    flexDirection: "column",
    gap: "2px",
    minWidth: 0,
  },
  // Descrição numa linha só: com controle conectado a barra de dicas
  // (canto inferior direito) cobria a 2ª linha do card de Sistema.
  desc: {
    color: tokens.colorNeutralForeground3,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
    "@media (max-width: 760px), (max-height: 500px)": { whiteSpace: "normal" },
  },
  title: { display: "flex", alignItems: "center", gap: tokens.spacingHorizontalS, minWidth: 0 },
  badge: { flexShrink: 0 },
  ellipsis: {
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
    "@media (max-width: 760px), (max-height: 500px)": { whiteSpace: "normal" },
  },
});

function SettingsCardTitle({ title, count }: { title: string; count: number }) {
  const { t } = useTranslation();
  const s = useStyles();
  return (
    <span className={s.title}>
      <Subtitle2 className={s.ellipsis}>{title}</Subtitle2>
      {count > 0 && (
        <CounterBadge
          className={s.badge}
          count={count}
          overflowCount={Number.MAX_SAFE_INTEGER}
          size="small"
          color="brand"
          aria-label={t("shell.settingsItems", { count })}
        />
      )}
    </span>
  );
}

export interface SettingsHubItem {
  to: string;
  icon: ReactElement;
  title: string;
  description: string;
}

/**
 * Cards de uma subcategoria das Configurações (Aparência › Temas / Papel de
 * parede, Decorações › Shaders / Molduras) com a MESMA cara dos cards do
 * hub, direto na página (sem o card geral atrás — ele só aparece dentro da
 * opção escolhida; pedido do usuário).
 */
export function SettingsHubCards({ items, label }: { items: SettingsHubItem[]; label: string }) {
  const s = useStyles();
  const countFor = useSettingsBadges();
  const parent = useResolvedPath(".").pathname.replace(/\/$/, "");
  return (
    <nav className={s.grid} aria-label={label}>
      {items.map((it, i) => (
        <Link key={it.to} to={it.to} className={s.card} style={{ animationDelay: `${i * 30}ms` }}>
          <span className={s.icon}>{it.icon}</span>
          <span className={s.text}>
            {/* `to` absoluto: categoria de um grupo (`/settings/perfil`). */}
            <SettingsCardTitle
              title={it.title}
              count={countFor(it.to.startsWith("/") ? it.to : parent + "/" + it.to)}
            />
            <Body1 className={s.desc}>{it.description}</Body1>
          </span>
        </Link>
      ))}
    </nav>
  );
}

/** Nome e descrição de um grupo: o de várias categorias tem os seus; o de
 *  uma categoria só usa os da categoria. */
function groupText(t: (k: string) => string, g: SettingsGroup) {
  return g.sections.length > 1
    ? { title: t(`settings.groups.${g.id}`), description: t(`settings.groupDesc.${g.id}`) }
    : { title: t(`settings.tabs.${g.id}`), description: t(`settings.desc.${g.id}`) };
}

/**
 * Entrada das Configurações: os 6 grupos em 2 colunas, como as Configurações
 * do Xbox (`SETTINGS_GROUPS`). O card de Conta mostra o avatar no lugar do
 * ícone; o contador soma as pendências das categorias do grupo.
 */
export function SettingsHome() {
  const { t } = useTranslation();
  const s = useStyles();
  const profile = useEffectiveProfile();
  const countFor = useSettingsBadges();

  return (
    <nav className={s.grid} aria-label={t("settings.title")}>
      {SETTINGS_GROUPS.map((g, i) => {
        const { title, description } = groupText(t as (k: string) => string, g);
        const count = g.sections.reduce((n, key) => n + countFor("/settings/" + key), 0);
        return (
          <Link key={g.key} to={g.key} className={s.card} style={{ animationDelay: `${i * 30}ms` }}>
            <span className={s.icon}>
              {g.id === "account" && profile ? (
                <ProfileAvatar profile={profile} size={32} tier={profile.tierColors} />
              ) : (
                <g.Icon />
              )}
            </span>
            <span className={s.text}>
              <SettingsCardTitle title={title} count={count} />
              <Body1 className={s.desc}>{description}</Body1>
            </span>
          </Link>
        );
      })}
    </nav>
  );
}

/** Grade de um grupo de várias categorias (`/settings/conta`, `/dispositivos`,
 *  `/jogos`): um card por categoria, com o mesmo visual da entrada. */
export function SettingsGroupHub({ groupKey }: { groupKey: "conta" | "dispositivos" | "jogos" }) {
  const { t } = useTranslation();
  const profile = useEffectiveProfile();
  const group = hubGroup(groupKey)!;
  const items: SettingsHubItem[] = group.sections.map((key) => {
    const section = SETTINGS_SECTIONS.find((x) => x.key === key)!;
    const Icon = section.Icon;
    const isProfile = section.id === "profile";
    return {
      to: "/settings/" + key,
      icon:
        isProfile && profile ? (
          <ProfileAvatar profile={profile} size={32} tier={profile.tierColors} />
        ) : isProfile ? (
          <PersonRegular />
        ) : (
          <Icon />
        ),
      title: isProfile && profile?.name ? profile.name : t(`settings.tabs.${section.id}`),
      description: isProfile && profile?.name
        ? `${t("settings.tabs.profile")} · ${t("settings.desc.profile")}`
        : t(`settings.desc.${section.id}`),
    };
  });
  return <SettingsHubCards items={items} label={t(`settings.groups.${group.id}` as "settings.groups.account")} />;
}
