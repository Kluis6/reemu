import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { getAspect, setAspect, type AspectValue } from '../lib/tauri'
import { errorToast } from '../lib/toast'
import { useToastStore } from '../stores/useToastStore'
import { BlockGroup, SelectBlock } from './SettingBlock'

/**
 * Formato da imagem do jogo, na aba Emulador. Proporção: decisão do ReEmu, em
 * cascata jogo → plataforma → todos; aqui se edita só o jogo. O widescreen
 * 16:9 é opção do próprio core e fica nas opções do core (`CoreOptions`).
 */
export function GameImageOptions({
  romId,
  leading,
  trailing,
}: {
  romId: string
  /** Primeira coluna da linha: o seletor de core. */
  leading?: ReactNode
  /** Depois da proporção: a versão e região do jogo. */
  trailing?: ReactNode
}) {
  const { t } = useTranslation()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)

  const aspectKey = ['aspect', romId]
  const aspect = useQuery({ queryKey: aspectKey, queryFn: () => getAspect(romId), retry: false })
  const atRom = aspect.data?.atRom ?? ''
  const change = useMutation({
    mutationFn: (value: string) => setAspect('rom', romId, (value || null) as AspectValue | null),
    onSuccess: () => qc.invalidateQueries({ queryKey: aspectKey }),
    onError: (e) => push(errorToast(e, 'changeAspect')),
  })

  return (
    <BlockGroup>
      {leading}
      <SelectBlock
        label={t('game.image.aspect')}
        description={t('game.image.aspectHint')}
        value={atRom}
        disabled={change.isPending}
        options={[
          { value: '', label: t('game.image.inherit') },
          { value: 'core', label: t('game.image.core') },
          { value: '4:3', label: '4:3' },
          { value: '16:9', label: '16:9' },
          { value: 'fill', label: t('game.image.fill') },
        ]}
        onChange={(value) => change.mutate(value)}
      />
      {trailing}
    </BlockGroup>
  )
}
