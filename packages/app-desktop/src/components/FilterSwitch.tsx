import { Body1, Switch, makeStyles, mergeClasses, tokens } from '@fluentui/react-components'

const useStyles = makeStyles({
  root: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    boxSizing: 'border-box',
    minHeight: '48px',
    maxWidth: '100%',
    columnGap: tokens.spacingHorizontalM,
    padding: `0 ${tokens.spacingHorizontalM} 0 ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
    transitionProperty: 'background-color',
    transitionDuration: tokens.durationFaster,
    transitionTimingFunction: tokens.curveEasyEase,
  },
  // Como o `ToggleBlock` (SettingBlock.tsx): a caixa inteira responde ao
  // mouse e ao controle.
  pressable: {
    cursor: 'pointer',
    ':hover': { backgroundColor: tokens.colorNeutralBackground3Hover },
    ':active': { backgroundColor: tokens.colorNeutralBackground3Pressed },
  },
  // sem a margem do indicador, que deixava a caixa mais alta e desalinhava
  // a borda direita
  switch: { flexShrink: 0, '& .fui-Switch__indicator': { margin: 0 } },
})

export function FilterSwitch({ label, checked, onCheckedChange, className, disabled }: {
  label: string
  checked: boolean
  onCheckedChange: (checked: boolean) => void
  className?: string
  disabled?: boolean
}) {
  const s = useStyles()
  return (
    // `reemu-block`: o anel de foco e de hover contorna a caixa, não o switch
    // de dentro (index.css), igual aos blocos de opção das Configurações.
    <label className={mergeClasses('reemu-block', s.root, !disabled && s.pressable, className)}>
      <Body1>{label}</Body1>
      <Switch
        className={s.switch}
        checked={checked}
        disabled={disabled}
        onChange={(_, data) => onCheckedChange(data.checked)}
      />
    </label>
  )
}
