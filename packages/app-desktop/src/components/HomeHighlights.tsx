import { makeStyles, mergeClasses, tokens } from "@fluentui/react-components";
import { useTranslation } from "react-i18next";
import { wallpaperPosterUrl } from "../lib/wallpapers";
import { CARD_SHADOW } from "../styles/elevation";
import { CARD_GAP } from "../styles/metrics";
import { useBrowseStyles } from "../styles/xbox";
import { SectionHeader } from "./SectionHeader";

const useStyles = makeStyles({
  grid: {
    display: "grid",
    gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
    gap: `${CARD_GAP}px`,
    "@media (max-width: 760px)": { gridTemplateColumns: "minmax(0, 1fr)" },
  },
  card: {
    display: "grid",
    alignItems: "end",
    position: "relative",
    isolation: "isolate",
    overflow: "hidden",
    aspectRatio: "2 / 1",
    minHeight: "140px",
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: "var(--reemuSurface2)",
    boxShadow: CARD_SHADOW,
    color: "#fff",
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      zIndex: -1,
      backgroundImage: "linear-gradient(180deg, transparent 20%, rgb(12 14 20 / 76%) 64%, rgb(12 14 20 / 95%))",
    },
    "@media (forced-colors: active)": {
      color: "CanvasText",
      backgroundColor: "Canvas",
      border: "1px solid CanvasText",
    },
  },
  compact: {
    aspectRatio: "auto",
    minHeight: "clamp(100px, 9vw, 140px)",
    "&::before": {
      backgroundImage: "linear-gradient(90deg, #0c0e14 6%, rgb(12 14 20 / 88%) 48%, transparent), linear-gradient(0deg, rgb(12 14 20 / 62%), transparent 80%)",
    },
  },
  art: {
    position: "absolute",
    inset: 0,
    zIndex: -2,
    width: "100%",
    height: "100%",
    objectFit: "cover",
    "@media (forced-colors: active)": { display: "none" },
  },
  compactArt: { left: "auto", width: "72%" },
  text: {
    display: "grid",
    gap: "4px",
    padding: "clamp(12px, 1.4vw, 20px)",
    overflowWrap: "anywhere",
  },
  title: {
    margin: 0,
    fontSize: tokens.fontSizeBase500,
    lineHeight: tokens.lineHeightBase500,
    fontWeight: tokens.fontWeightSemibold,
  },
  description: {
    margin: 0,
    fontSize: tokens.fontSizeBase300,
    lineHeight: tokens.lineHeightBase300,
    color: "#e0e0e0",
    "@media (forced-colors: active)": { color: "CanvasText" },
  },
});

type Highlight = {
  id: string;
  title: string;
  description?: string;
  imageUrl: string;
};

export function HomeHighlights() {
  const { t } = useTranslation();
  const s = useStyles();
  const browse = useBrowseStyles();
  const title = t("home.highlights.title");
  const items: Highlight[] = [
    {
      id: "alvanista",
      title: t("home.highlights.alvanista"),
      description: t("home.highlights.alvanistaPreview"),
      imageUrl: wallpaperPosterUrl("1"),
    },
    {
      id: "videos",
      title: t("home.highlights.videos"),
      description: t("home.highlights.videosPreview"),
      imageUrl: wallpaperPosterUrl("3"),
    },
    {
      id: "streams",
      title: t("home.highlights.streams"),
      imageUrl: wallpaperPosterUrl("2"),
    },
    {
      id: "community",
      title: t("home.highlights.community"),
      imageUrl: wallpaperPosterUrl("6"),
    },
  ];

  return (
    <section className={browse.section} aria-label={title}>
      <SectionHeader title={title} />
      <div className={s.grid}>
        {items.map(({ id, title, description, imageUrl }, index) => {
          const compact = index >= 2;
          return (
            <article key={id} className={mergeClasses(s.card, compact && s.compact)}>
              <img alt="" className={mergeClasses(s.art, compact && s.compactArt)} src={imageUrl} loading="lazy" />
              <div className={s.text}>
                <h3 className={s.title}>{title}</h3>
                {description && <p className={s.description}>{description}</p>}
              </div>
            </article>
          );
        })}
      </div>
    </section>
  );
}
