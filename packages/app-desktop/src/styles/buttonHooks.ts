import {
  createCustomFocusIndicatorStyle,
  makeStyles,
  mergeClasses,
  shorthands,
  tokens,
} from '@fluentui/react-components'
import type { CSSProperties } from 'react'

/** O FluentProvider aplica o indicador de foco também nos portais.
 * Nos botões secundários, redirecionamos só as cores padrão do Fluent.
 * A tela ainda pode escolher o próprio preenchimento e o raio do botão. */
const SECONDARY_VARS = {
  '--colorNeutralBackground1': 'var(--reemuControlFill)',
  '--colorNeutralBackground1Hover': 'var(--reemuControlFillHover)',
  '--colorNeutralBackground1Pressed': 'var(--reemuControlFillPressed)',
  '--colorNeutralStroke1': 'transparent',
  '--colorNeutralStroke1Hover': 'transparent',
  '--colorNeutralStroke1Pressed': 'transparent',
} as CSSProperties

// O Tabster usa o mesmo indicador para teclado e controle. O ::before já
// existe em repouso (index.css) para o WebView repintar o brilho ao sair.
const useFocusStyles = makeStyles({
  button: createCustomFocusIndicatorStyle({
    ...shorthands.borderColor('transparent !important'),
    outline: `3px solid ${tokens.colorBrandStroke1} !important`,
    outlineOffset: '3px !important',
    boxShadow: 'none !important',
    overflow: 'visible !important',
    '::before': {
      boxShadow: `0 0 12px color-mix(in srgb, ${tokens.colorBrandStroke1} 45%, transparent)`,
    },
  }, { customizeSelector: (selector) => `${selector}:not(:disabled, [aria-disabled="true"])` }),
})

type ButtonLikeState = {
  appearance?: string
  root: { className?: string; style?: CSSProperties }
}

// Os ganchos de estilo do Fluent recebem o estado mutável antes do render.
function applyIndicator(state: unknown, indicator: string) {
  const s = state as ButtonLikeState
  s.root.className = mergeClasses(s.root.className, indicator)
  return s
}

function useButtonIndicator(state: unknown) {
  applyIndicator(state, useFocusStyles().button)
}

function useReemuButtonStyles(state: unknown) {
  const s = applyIndicator(state, useFocusStyles().button)
  if (s.appearance === 'secondary') s.root.style = { ...SECONDARY_VARS, ...s.root.style }
}

export const BUTTON_STYLE_HOOKS = {
  // Os botões compostos do Fluent chamam apenas o gancho da própria variante.
  useBreadcrumbButtonStyles_unstable: useButtonIndicator,
  useCompoundButtonStyles_unstable: useButtonIndicator,
  useToolbarButtonStyles_unstable: useButtonIndicator,
  useToolbarToggleButtonStyles_unstable: useButtonIndicator,
  useToolbarRadioButtonStyles_unstable: useButtonIndicator,
  useButtonStyles_unstable: useReemuButtonStyles,
  useToggleButtonStyles_unstable: useReemuButtonStyles,
  useMenuButtonStyles_unstable: useReemuButtonStyles,
}
