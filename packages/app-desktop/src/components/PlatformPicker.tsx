import {
  Button,
  makeStyles,
  MenuButton,
  mergeClasses,
  Popover,
  PopoverSurface,
  PopoverTrigger,
  tokens,
} from "@fluentui/react-components";
import { useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

export interface PlatformOption {
  id: string;
  label: string;
  count: number;
}

/** O card em grade do filtro de plataforma; também usado pelo
 *  `MultiSelectBlock` com `grid` (modal "Onde aplicar o shader"). */
export const usePlatformGridStyles = makeStyles({
  // Um card grande em vez de uma lista estreita: com dezenas de plataformas,
  // a lista do `Menu` (até 300 px de largura, guia de uso do Fluent 2) ficava
  // longa e rolava. Aqui as plataformas se distribuem em colunas.
  surface: {
    boxSizing: "border-box",
    // Largura útil da página (`widthRef`); sem ela, um teto que cabe na janela.
    width: "min(880px, calc(100vw - 160px))",
    // metade dos 24 px do card geral (pedido do usuário)
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusXLarge,
    backgroundColor: "var(--reemuSurface1)",
    overflowY: "auto",
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalL,
    ["--colorNeutralBackground2" as string]: "var(--reemuSurface2)",
    ["--colorNeutralBackground2Hover" as string]: "var(--reemuSurface2Hover)",
    ["--colorNeutralBackground2Pressed" as string]: "var(--reemuSurface2Pressed)",
  },
  grid: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fill, minmax(200px, 1fr))",
    gap: tokens.spacingHorizontalS,
  },
  option: {
    width: "100%",
    minHeight: "44px",
    justifyContent: "space-between",
    columnGap: tokens.spacingHorizontalM,
    textAlign: "left",
    fontWeight: tokens.fontWeightRegular,
  },
  secondary: {
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    border: `1px solid ${tokens.colorNeutralBackground2} !important`,
    ":hover": {
      backgroundColor: `${tokens.colorNeutralBackground2Hover} !important`,
    },
  },
  label: {
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
  meta: {
    display: "inline-flex",
    alignItems: "center",
    columnGap: tokens.spacingHorizontalXS,
    flexShrink: 0,
    fontVariantNumeric: "tabular-nums",
    opacity: 0.85,
  },
});

/**
 * Filtro de plataforma da Biblioteca: o botão abre um card com as plataformas
 * em colunas ("Todas as plataformas" primeiro), cada uma com o número de jogos.
 * O controle e as setas andam pela grade como em qualquer `PopoverSurface`
 * (`lib/focusNav.ts`); B/Esc fecha.
 */
export function PlatformPicker({
  value,
  options,
  total,
  onChange,
  triggerClassName,
  widthRef,
}: {
  value: string;
  options: PlatformOption[];
  total: number;
  onChange: (value: string) => void;
  triggerClassName?: string;
  /** Contêiner cuja largura o card ocupa (a área útil da página). */
  widthRef?: RefObject<HTMLElement | null>;
}) {
  const { t } = useTranslation();
  const s = usePlatformGridStyles();
  const [open, setOpen] = useState(false);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const current = options.find((o) => o.id === value);
  const [width, setWidth] = useState<number | null>(null);

  // Ao abrir, o foco vai para a opção marcada (como no `Menu`), não para a
  // primeira da grade.
  useEffect(() => {
    if (!open) return;
    const id = requestAnimationFrame(() => {
      surfaceRef.current
        ?.querySelector<HTMLButtonElement>('button[aria-pressed="true"]')
        ?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [open]);

  const pick = (id: string) => {
    onChange(id);
    setOpen(false);
    // Volta o foco ao botão: ao escolher pelo controle, o foco ficava na
    // página e o próximo pulso recomeçava do topo.
    requestAnimationFrame(() => triggerRef.current?.focus());
  };

  const option = (id: string, label: string, count: number) => {
    // A selecionada (inclusive "Todas") é marcada só pelo fundo primary,
    // sem ícone de check (pedido do usuário).
    const selected = id === value;
    return (
      <Button
        key={id}
        type="button"
        appearance={selected ? "primary" : "secondary"}
        aria-pressed={selected}
        className={mergeClasses(s.option, !selected && s.secondary)}
        onClick={() => pick(id)}
      >
        <span className={s.label}>{label}</span>
        <span className={s.meta}>{count}</span>
      </Button>
    );
  };

  return (
    <Popover
      open={open}
      onOpenChange={(_, d) => {
        // Mede ao abrir: a largura da página muda com a janela.
        if (d.open) setWidth(widthRef?.current?.getBoundingClientRect().width ?? null);
        setOpen(d.open);
      }}
      positioning={{ position: "below", align: "start", autoSize: "height" }}
      trapFocus
    >
      <PopoverTrigger disableButtonEnhancement>
        <MenuButton
          ref={triggerRef}
          appearance="secondary"
          className={triggerClassName}
          aria-expanded={open}
        >
          {current ? current.label : t("common.platform")}
        </MenuButton>
      </PopoverTrigger>
      <PopoverSurface
        ref={surfaceRef}
        className={s.surface}
        style={width ? { width: `${width}px` } : undefined}
        aria-label={t("common.platform")}
        data-testid="platform-picker"
      >
        {/* "Todas as plataformas" é só o primeiro item da grade, igual aos
            outros (pedido do usuário). */}
        <div className={s.grid}>
          {option("all", t("library.allPlatforms"), total)}
          {options.map((o) => option(o.id, o.label, o.count))}
        </div>
      </PopoverSurface>
    </Popover>
  );
}
