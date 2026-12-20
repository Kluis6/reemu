import {
  Body1,
  Button,
  Caption1,
  Menu,
  MenuItemCheckbox,
  MenuItemRadio,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Popover,
  PopoverSurface,
  PopoverTrigger,
  Switch,
  makeStyles,
  mergeClasses,
  tokens,
} from "@fluentui/react-components";
import { ChevronDownRegular } from "@fluentui/react-icons";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { usePlatformGridStyles } from "./PlatformPicker";

// Blocos de opção no modelo das configurações do console (capturas em
// docs/design/screenshots/referencia-xbox): o foco contorna o bloco inteiro, o
// valor fica à vista e a lista de um seletor abre sobre o próprio bloco.
const useStyles = makeStyles({
  group: {
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalM,
  },
  grid: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fill, minmax(min(300px, 100%), 1fr))",
    gap: tokens.spacingHorizontalM,
  },
  fillGrid: {
    gridTemplateColumns: "repeat(auto-fit, minmax(min(300px, 100%), 1fr))",
  },
  // O grupo mede a própria largura (opt-in: a contenção de largura não serve
  // a um pai que encolhe ao conteúdo) para o bloco `span2` saber quantas
  // colunas a grade tem.
  measured: { containerType: "inline-size", containerName: "settings-grid" },
  block: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    columnGap: tokens.spacingHorizontalL,
    minHeight: "72px",
    boxSizing: "border-box",
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: "var(--reemuControlFill)",
    color: tokens.colorNeutralForeground1,
    transitionProperty: "background-color",
    transitionDuration: tokens.durationFaster,
    transitionTimingFunction: tokens.curveEasyEase,
  },
  pressable: {
    cursor: "pointer",
    ":hover": { backgroundColor: "var(--reemuControlFillHover)" },
    ":active": { backgroundColor: "var(--reemuControlFillPressed)" },
  },
  // `Button` do Fluent: herda o foco e o hover do app; só o desenho é do bloco.
  selectBlock: {
    width: "100%",
    height: "100%",
    fontWeight: tokens.fontWeightRegular,
    textAlign: "left",
    border: "none",
  },
  field: {
    flexDirection: "column",
    alignItems: "stretch",
    rowGap: tokens.spacingVerticalS,
  },
  wide: { gridColumn: "1 / -1" },
  // Duas colunas só quando a grade tem três (3 × 300 + 2 × 12 de espaço =
  // 924): o vizinho fica na mesma linha. Com menos colunas, uma só — sem
  // criar uma coluna a mais.
  span2: { "@container settings-grid (min-width: 924px)": { gridColumn: "span 2" } },
  // Dentro de uma faixa de lista (Gerenciar biblioteca, Controles): mais baixo,
  // pra caber na altura da faixa sem empurrá-la.
  compact: {
    minHeight: "48px",
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalM}`,
  },
  // Sobre uma superfície da mesma cor do bloco (faixa de lista, card, dialog):
  // um tom acima, o fundo dos botões do app.
  raised: {
    backgroundColor: "var(--reemuControlFill)",
    ":hover": { backgroundColor: "var(--reemuControlFillHover)" },
    ":hover:active": { backgroundColor: "var(--reemuControlFillPressed)" },
  },
  text: {
    display: "flex",
    flexDirection: "column",
    rowGap: "2px",
    minWidth: 0,
  },
  secondary: { color: tokens.colorNeutralForeground3 },
  chevron: { flexShrink: 0, fontSize: "20px" },
  // Sem o espaço do `Switch`, que desalinhava a borda direita dos blocos.
  switch: { flexShrink: 0, "& .fui-Switch__indicator": { margin: 0 } },
  // O Fluent limita o item a 290 px: sem isso, o texto quebra num menu mais largo.
  popover: {
    maxWidth: "none",
    overflowY: "auto",
    "& [role^='menuitem']": { maxWidth: "none" },
  },
});

/** Grupo de blocos, com título opcional acima. */
export function BlockGroup({
  title,
  children,
  fill,
  measured,
}: {
  title?: string;
  children: ReactNode;
  fill?: boolean;
  /** A grade mede a própria largura: precisa estar ligado para um
   *  `ToggleBlock span2` dentro dela. */
  measured?: boolean;
}) {
  const s = useStyles();
  return (
    <section className={s.group}>
      {title && <Body1 as="h3" style={{ margin: 0 }}>{title}</Body1>}
      <div className={mergeClasses(s.grid, fill && s.fillGrid, measured && s.measured)}>{children}</div>
    </section>
  );
}

/** Liga e desliga com efeito imediato: `Switch`, conforme o uso do Fluent 2. O
 *  `<label>` faz o bloco inteiro responder ao clique. */
export function ToggleBlock({
  label,
  description,
  checked,
  disabled,
  busy,
  span2,
  onChange,
}: {
  label: string;
  description?: string;
  checked: boolean;
  disabled?: boolean;
  /** Uma ação em curso: o controle segue focável (o foco do controle não some). */
  busy?: boolean;
  /** Ocupa duas colunas quando a grade tem três (descrição longa); pede o
   *  `BlockGroup measured`. */
  span2?: boolean;
  onChange: (checked: boolean) => void;
}) {
  const s = useStyles();
  return (
    <label className={mergeClasses("reemu-block", s.block, !disabled && s.pressable, span2 && s.span2)}>
      <span className={s.text}>
        <Body1>{label}</Body1>
        {description && <Caption1 className={s.secondary}>{description}</Caption1>}
      </span>
      <Switch
        className={s.switch}
        checked={checked}
        disabled={disabled}
        aria-busy={busy || undefined}
        onChange={(_, d) => onChange(d.checked)}
      />
    </label>
  );
}

/** Seletor com rótulo e valor em duas linhas. Usa o `Menu` com `MenuItemRadio`
 *  em vez do `Dropdown`: a navegação por controle já trata `role="menu"` como
 *  camada, e o `Dropdown` depende de setas no próprio campo. */
export function SelectBlock({
  label,
  description,
  placeholder,
  value,
  options,
  disabled,
  onChange,
  compact,
  raised,
  className,
}: {
  label: string;
  description?: string;
  placeholder?: string;
  disabled?: boolean;
  value: string;
  options: readonly { value: string; label: string }[];
  onChange: (value: string) => void;
  /** Mais baixo, pra faixas de lista. */
  compact?: boolean;
  /** Fundo um tom acima, pra quando fica sobre a cor do próprio bloco. */
  raised?: boolean;
  className?: string;
}) {
  const s = useStyles();
  const [open, setOpen] = useState(false);
  const popover = useRef<HTMLDivElement>(null);
  const current = options.find((o) => o.value === value)?.label ?? placeholder ?? "";

  // A lista abre com o item atual em foco, não com o primeiro.
  useEffect(() => {
    if (!open) return;
    const frame = requestAnimationFrame(() => {
      popover.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [open]);

  return (
    <Menu
      open={open}
      onOpenChange={(_, d) => setOpen(d.open)}
      checkedValues={{ value: [value] }}
      onCheckedValueChange={(_, d) => {
        const next = d.checkedItems[0];
        if (next !== undefined) onChange(next);
      }}
      // `autoSize`: lista longa de um core rola por dentro, sem passar da janela
      positioning={{
        position: "below",
        align: "start",
        coverTarget: true,
        matchTargetSize: "width",
        autoSize: "height",
      }}
    >
      <MenuTrigger disableButtonEnhancement>
        <Button
          appearance="transparent"
          className={mergeClasses(s.block, s.pressable, s.selectBlock, compact && s.compact, raised && s.raised, className)}
          aria-label={`${label}: ${current}`}
          disabled={disabled}
          aria-description={description}
        >
          <span className={s.text}>
            <Body1>{label}</Body1>
            <Caption1 className={s.secondary}>{current}</Caption1>
          </span>
          <ChevronDownRegular className={s.chevron} />
        </Button>
      </MenuTrigger>
      <MenuPopover ref={popover} className={s.popover}>
        <MenuList>
          {options.map((o) => (
            <MenuItemRadio key={o.value} name="value" value={o.value}>
              {o.label}
            </MenuItemRadio>
          ))}
        </MenuList>
      </MenuPopover>
    </Menu>
  );
}

/**
 * `SelectBlock` de escolha múltipla: a lista fica aberta enquanto se marca
 * (`persistOnItemClick` do `Menu` do Fluent, @fluentui/react-menu 9.25) e
 * sempre sobra ao menos um item marcado. O valor mostra os nomes marcados.
 * Com `grid`, abre o card em grade do filtro de plataforma da Biblioteca
 * (`PlatformPicker`) no lugar da lista, sem a contagem de jogos.
 */
export function MultiSelectBlock({
  label,
  values,
  options,
  disabled,
  onChange,
  compact,
  className,
  grid,
}: {
  label: string;
  values: readonly string[];
  options: readonly { value: string; label: string }[];
  disabled?: boolean;
  onChange: (values: string[]) => void;
  compact?: boolean;
  className?: string;
  /** Abre o card em grade do filtro de plataforma da Biblioteca. */
  grid?: boolean;
}) {
  const s = useStyles();
  const g = usePlatformGridStyles();
  const [open, setOpen] = useState(false);
  const popover = useRef<HTMLDivElement>(null);
  const current = options
    .filter((o) => values.includes(o.value))
    .map((o) => o.label)
    .join(", ");

  // Abre com o primeiro marcado em foco (na grade, o botão com `aria-pressed`).
  // Na grade, rola até ele um quadro depois: no primeiro o card ainda não tem
  // a altura do `autoSize` e o foco não rola nada.
  useEffect(() => {
    if (!open) return;
    let second = 0;
    const frame = requestAnimationFrame(() => {
      const first = popover.current?.querySelector<HTMLElement>(
        '[aria-checked="true"], [aria-pressed="true"]',
      );
      first?.focus();
      if (grid && first) {
        second = requestAnimationFrame(() => first.scrollIntoView?.({ block: "nearest" }));
      }
    });
    return () => {
      cancelAnimationFrame(frame);
      cancelAnimationFrame(second);
    };
  }, [open, grid]);

  const trigger = (
    <Button
      appearance="transparent"
      className={mergeClasses(s.block, s.pressable, s.selectBlock, compact && s.compact, className)}
      aria-label={`${label}: ${current}`}
      aria-expanded={grid ? open : undefined}
      disabled={disabled}
    >
      <span className={s.text}>
        <Body1>{label}</Body1>
        <Caption1 className={s.secondary}>{current}</Caption1>
      </span>
      <ChevronDownRegular className={s.chevron} />
    </Button>
  );

  if (grid) {
    // Marcar não fecha o card (como o `persistOnItemClick` da lista); fecha
    // com B/Esc ou clicando fora.
    const toggle = (v: string) => {
      const set = new Set(values);
      if (set.has(v)) set.delete(v);
      else set.add(v);
      const next = options.map((o) => o.value).filter((x) => set.has(x));
      if (next.length > 0) onChange(next);
    };
    return (
      <Popover
        open={open}
        onOpenChange={(_, d) => setOpen(d.open)}
        // Sempre abaixo do bloco e centrado nele (`pinned`: sem virar para
        // cima quando a grade não cabe; @fluentui/react-positioning). A altura
        // se ajusta ao que sobra da janela (com 24 px de respiro embaixo,
        // `overflowBoundaryPadding`) e a grade rola por dentro.
        positioning={{
          position: "below",
          align: "center",
          pinned: true,
          autoSize: "height",
          overflowBoundaryPadding: 24,
        }}
        trapFocus
      >
        <PopoverTrigger disableButtonEnhancement>{trigger}</PopoverTrigger>
        <PopoverSurface ref={popover} className={g.surface} aria-label={label}>
          <div className={g.grid}>
            {options.map((o) => {
              const on = values.includes(o.value);
              return (
                <Button
                  key={o.value}
                  type="button"
                  appearance={on ? "primary" : "secondary"}
                  aria-pressed={on}
                  className={mergeClasses(g.option, !on && g.secondary)}
                  onClick={() => toggle(o.value)}
                >
                  <span className={g.label}>{o.label}</span>
                </Button>
              );
            })}
          </div>
        </PopoverSurface>
      </Popover>
    );
  }

  return (
    <Menu
      open={open}
      onOpenChange={(_, d) => setOpen(d.open)}
      persistOnItemClick
      checkedValues={{ values: [...values] }}
      onCheckedValueChange={(_, d) => {
        // na ordem da lista; desmarcar o último não vale (fica sem escopo)
        const next = options.map((o) => o.value).filter((v) => d.checkedItems.includes(v));
        if (next.length > 0) onChange(next);
      }}
      positioning={{
        position: "below",
        align: "start",
        coverTarget: true,
        matchTargetSize: "width",
        autoSize: "height",
      }}
    >
      <MenuTrigger disableButtonEnhancement>{trigger}</MenuTrigger>
      <MenuPopover ref={popover} className={s.popover}>
        <MenuList>
          {options.map((o) => (
            <MenuItemCheckbox key={o.value} name="values" value={o.value}>
              {o.label}
            </MenuItemCheckbox>
          ))}
        </MenuList>
      </MenuPopover>
    </Menu>
  );
}

/** Bloco para o que não é liga/desliga nem lista, como campos de texto e sliders.
 *  `focusBlock`: o foco contorna o bloco, como no slider das capturas do console. */
export function FieldBlock({
  wide,
  focusBlock,
  children,
}: {
  wide?: boolean;
  focusBlock?: boolean;
  children: ReactNode;
}) {
  const s = useStyles();
  return (
    <div className={mergeClasses(focusBlock && "reemu-block", s.block, s.field, wide && s.wide)}>
      {children}
    </div>
  );
}
