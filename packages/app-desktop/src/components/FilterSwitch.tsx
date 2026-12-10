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
    padding: '6px 4px 6px 16px',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
  },
})

export function FilterSwitch({ label, checked, onCheckedChange, className }: {
  label: string
  checked: boolean
  onCheckedChange: (checked: boolean) => void
  className?: string
}) {
  const s = useStyles()
  return (
    <label className={mergeClasses(s.root, className)}>
      <Body1>{label}</Body1>
      <Switch checked={checked} onChange={(_, data) => onCheckedChange(data.checked)} />
    </label>
  )
}
