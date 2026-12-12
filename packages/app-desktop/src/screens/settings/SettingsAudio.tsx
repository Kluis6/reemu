import { Body1, Button, Field, Input, makeStyles, tokens } from '@fluentui/react-components'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { LoadingState } from '../../components/EmptyState'
import { BlockGroup, FieldBlock, SelectBlock, ToggleBlock } from '../../components/SettingBlock'
import { errorToast, sysToast } from '../../lib/toast'
import {
  getAudioConfig,
  updateAudioConfig,
  voiceDevices,
  voiceSetDevices,
  type AudioConfig,
} from '../../lib/tauri'
import { useVoiceStore } from '../../stores/useVoiceStore'
import { useToastStore } from '../../stores/useToastStore'
import { useTranslation } from 'react-i18next'

const useStyles = makeStyles({
  section: { display: 'flex', flexDirection: 'column', gap: tokens.spacingVerticalL },
  save: { alignSelf: 'flex-start' },
})

export function SettingsAudio() {
  const { t } = useTranslation()
  const styles = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((s) => s.push)

  const { data, isLoading, isError } = useQuery({
    queryKey: ['audio-config'],
    queryFn: getAudioConfig,
    retry: false,
  })

  // Só as edições ficam em state; o resto vem da query (sem effect de sync).
  const [edits, setEdits] = useState<Partial<AudioConfig>>({})
  const draft = data ? { ...data, ...edits } : null
  const set = <K extends keyof AudioConfig>(key: K, value: AudioConfig[K]) =>
    setEdits((e) => ({ ...e, [key]: value }))

  const save = useMutation({
    mutationFn: (c: AudioConfig) => updateAudioConfig(c),
    onSuccess: () => {
      setEdits({})
      qc.invalidateQueries({ queryKey: ['audio-config'] })
      push(sysToast(t('audio.saved'), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'saveAudioConfig')),
  })

  const voicePhase = useVoiceStore((st) => st.status.phase)
  const devices = useQuery({
    queryKey: ['voice-devices'],
    queryFn: voiceDevices,
    enabled: voicePhase !== 'disabled',
    retry: false,
  })
  const setDevices = useMutation({
    mutationFn: (v: { input: string | null; output: string | null }) =>
      voiceSetDevices(v.input, v.output),
    onSuccess: (next) => qc.setQueryData(['voice-devices'], next),
    onError: (e) => push(errorToast(e, 'saveAudioConfig')),
  })
  const deviceOptions = (names: string[]) => [
    { value: '', label: t('audio.systemDefault') },
    ...names.map((n) => ({ value: n, label: n })),
  ]

  if (isLoading) return <LoadingState />
  if (isError || !draft)
    return <Body1>{t('audio.unavailable')}</Body1>

  return (
    <div className={styles.section}>
      <BlockGroup>
        <ToggleBlock
          label={t('audio.drc')}
          description={t('audio.drcHint')}
          checked={draft.rateControlEnabled}
          onChange={(checked) => set('rateControlEnabled', checked)}
        />
        <FieldBlock>
          <Field label={t('audio.delta')} hint={t('audio.deltaHint')}>
            <Input
              appearance="filled-darker"
              type="number"
              step={0.001}
              value={String(draft.rateControlDelta)}
              onChange={(_, d) => set('rateControlDelta', Number(d.value))}
            />
          </Field>
        </FieldBlock>
        <FieldBlock>
          <Field label={t('audio.device')}>
            <Input
              appearance="filled-darker"
              value={draft.outputDeviceId ?? ''}
              placeholder={t('audio.systemDefault')}
              onChange={(_, d) => set('outputDeviceId', d.value === '' ? null : d.value)}
            />
          </Field>
        </FieldBlock>
      </BlockGroup>
      {devices.data && (
        <BlockGroup>
          <SelectBlock
            label={t('voice.input')}
            value={devices.data.input ?? ''}
            options={deviceOptions(devices.data.inputs)}
            disabled={setDevices.isPending}
            onChange={(v) =>
              setDevices.mutate({ input: v === '' ? null : v, output: devices.data.output })
            }
          />
          <SelectBlock
            label={t('voice.output')}
            value={devices.data.output ?? ''}
            options={deviceOptions(devices.data.outputs)}
            disabled={setDevices.isPending}
            onChange={(v) =>
              setDevices.mutate({ input: devices.data.input, output: v === '' ? null : v })
            }
          />
        </BlockGroup>
      )}
      <Button
        className={styles.save}
        appearance="primary"
        disabled={save.isPending || Object.keys(edits).length === 0}
        onClick={() => save.mutate(draft)}
      >
        {t('common.save')}
      </Button>
    </div>
  )
}
