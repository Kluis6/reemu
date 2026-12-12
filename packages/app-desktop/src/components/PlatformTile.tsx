import { Card, makeStyles, mergeClasses, tokens } from "@fluentui/react-components";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { initials } from "../lib/initials";
import { useCardStyles } from "../styles/xbox";

// Padding do grupo 2×2 = gap entre as células — mesmo valor nos dois.
const TILE_GAP = "6px";

const useStyles = makeStyles({
  // `c.card` (mergeClasses) já cobre proporção/borda/padding/cursor — só
  // falta `minWidth: 0` (a caixa fica dentro de um grid, então sem isso o
  // conteúdo interno podia forçar a célula a crescer além da vaga).
  tile: {
    minWidth: 0,
  },
  // 2×2 de capas (2 colunas × 2 linhas, 4 células centralizadas): padding
  // responsivo em volta do grupo + gap entre as células, mesmo valor.
  grid: {
    width: "100%",
    height: "100%",
    // Sem isto, o padding SOMA em cima do width/height:100% (box-sizing
    // padrão do navegador é content-box) — o grid inteiro rendia 100% do
    // card PAI + o padding de sobra, vazando pra fora do card (medido:
    // card de 191px, grid saindo a 207px — os 16px do padding/gap
    // duplicados). `border-box` faz o padding entrar DENTRO do 100%.
    boxSizing: "border-box",
    borderRadius: tokens.borderRadiusLarge,
    overflowX: "hidden",
    overflowY: "hidden",
    display: "grid",
    gridTemplateColumns: "1fr 1fr",
    gridTemplateRows: "1fr 1fr",
    gap: TILE_GAP,
    // O mesmo fundo dos cards de jogo ao lado (`Background4` → `Background3`,
    // o `elevGradient` de `styles/xbox.ts`): com `Background1` este card
    // tinha a cor da própria página e sumia no fim da prateleira (Fluent 2 ›
    // Color: "Use lighter neutrals on surfaces").
    backgroundImage: "linear-gradient(160deg, var(--reemuCardTop), var(--reemuCardBottom))",
    boxShadow: "inset 0 0 0 1px var(--reemuCardStroke)",
    padding: TILE_GAP,
  },
  cell: {
    minWidth: 0,
    minHeight: 0,
    display: "grid",
    placeItems: "center",
    overflowX: "hidden",
    overflowY: "hidden",
    borderRadius: tokens.borderRadiusSmall,
    // célula sem capa: a cor da página — mais escura que o card no escuro,
    // cinza sobre o card branco no claro
    backgroundColor: "var(--reemuPage)",
    "& img": {
      width: "100%",
      height: "100%",
      objectFit: "cover",
      objectPosition: "center",
      // some até o onLoad — mesmo motivo do GameCard (evita mostrar a
      // imagem ainda decodificando).
      opacity: 0,
      // o zoom no hover/foco vem do `useCardStyles.card` (`[data-art] img`),
      // com a mesma transição da capa do GameCard
      transitionProperty: "transform, opacity",
      transitionDuration: `${tokens.durationSlow}, ${tokens.durationGentle}`,
      transitionTimingFunction: tokens.curveEasyEase,
      "&[data-loaded]": { opacity: 1 },
    },
  },
  init: { fontSize: "13px", opacity: 0.45 },
});

type Mini = { id: string; title: string; boxart?: string | null };

/** Uma célula do 2×2 — cai pras iniciais se a capa não carregar (URL de
 *  thumbnail remota que 404, por exemplo), em vez de deixar o ícone de
 *  imagem quebrada do navegador preso na tela. */
function TileCell({
  item,
  cellClassName,
  initClassName,
}: {
  item: Mini;
  cellClassName: string;
  initClassName: string;
}) {
  const [broken, setBroken] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const showArt = item.boxart && !broken;
  return (
    // `data-art`: cada célula recorta a própria capa e dá o mesmo zoom da
    // capa de um card de jogo quando o card recebe hover ou foco.
    <div className={cellClassName} data-art>
      {showArt ? (
        <img
          src={item.boxart ?? undefined}
          alt=""
          loading="lazy"
          // Ver GameCard.tsx — decode síncrono evita a capa aparecer com um
          // pedaço ainda não decodificado logo após o `onLoad`.
          decoding="sync"
          data-loaded={loaded ? "" : undefined}
          onLoad={() => setLoaded(true)}
          onError={() => setBroken(true)}
        />
      ) : (
        <span className={initClassName}>{initials(item.title)}</span>
      )}
    </div>
  );
}

/**
 * "Card de 4" no fim da prateleira de uma plataforma: 2×2 de capas (estilo
 * "Jump back in" do Xbox). No hover/foco faz o mesmo que um card de jogo: as
 * quatro capas dão zoom e "Todos os jogos" aparece embaixo, na faixa do nome
 * (`data-meta`). Clicar leva pra `/library/<systemId>`.
 * Mesmo `<Card>` do Fluent que o `GameCard` (não `<Button>`) — é dali que
 * vem o anel de hover/foco, pra ficar idêntico ao resto da prateleira.
 */
export function PlatformTile({
  sample,
  onClick,
  ariaLabel,
}: {
  sample: readonly Mini[];
  onClick: () => void;
  ariaLabel: string;
}) {
  const { t } = useTranslation();
  const s = useStyles();
  const c = useCardStyles();
  const cells = sample.slice(0, 4);
  return (
    <Card
      className={mergeClasses(c.card, s.tile)}
      appearance="filled"
      role="button"
      aria-label={ariaLabel}
      onClick={onClick}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onClick();
        }
      }}
    >
      <div className={s.grid}>
        {cells.map((m) => (
          <TileCell
            key={m.id}
            item={m}
            cellClassName={s.cell}
            initClassName={s.init}
          />
        ))}
        {Array.from({ length: Math.max(0, 4 - cells.length) }).map((_, i) => (
          <div key={`e${i}`} className={s.cell} />
        ))}
      </div>
      <div className={c.meta} data-meta>
        <span className={c.titleText}>{t("library.seeAllTile")}</span>
      </div>
    </Card>
  );
}
