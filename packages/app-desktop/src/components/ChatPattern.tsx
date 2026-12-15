import {
  BoardGamesRegular,
  ChatMultipleRegular,
  ChatRegular,
  CrownRegular,
  EmojiLaughRegular,
  GamesRegular,
  HeadphonesRegular,
  HeartRegular,
  JoystickRegular,
  MedalRegular,
  MicRegular,
  PeopleRegular,
  PersonAddRegular,
  PuzzlePieceRegular,
  RocketRegular,
  SendRegular,
  SparkleRegular,
  StarRegular,
  TargetArrowRegular,
  TrophyRegular,
  type FluentIcon,
} from '@fluentui/react-icons'
import { makeStyles, tokens } from '@fluentui/react-components'
import { useId } from 'react'

/**
 * Fundo das conversas (Mensagens): um padrão de ícones do sistema que
 * lembram jogos e contatos, repetido em mosaico atrás das mensagens, no
 * espírito do fundo de conversa de apps de chat, com desenho próprio.
 *
 * É um `<pattern>` de SVG (W3C SVG 1.1 › Paint Servers › Patterns,
 * https://www.w3.org/TR/SVG11/pservers.html#Patterns): o ladrilho com
 * `patternUnits="userSpaceOnUse"` se repete sozinho e um `<rect>` com
 * `fill="url(#id)"` cobre a área. Os ícones são os `*Regular` do Fluent, que
 * usam `currentColor`: a cor vem do tema (`colorNeutralForeground1`) com
 * opacidade baixa, então funciona nos temas claros e escuros.
 */

const TILE = 360

/** Ícone, posição (canto superior esquerdo), tamanho e giro, no ladrilho. */
const ITEMS: ReadonlyArray<readonly [FluentIcon, number, number, number, number]> = [
  [GamesRegular, 14, 18, 34, -12],
  [ChatRegular, 108, 10, 26, 8],
  [TrophyRegular, 196, 26, 30, -6],
  [PeopleRegular, 290, 12, 32, 10],
  [JoystickRegular, 52, 98, 28, 14],
  [HeartRegular, 150, 92, 22, -14],
  [HeadphonesRegular, 236, 104, 30, 6],
  [StarRegular, 322, 96, 22, -10],
  [PersonAddRegular, 10, 186, 28, 4],
  [PuzzlePieceRegular, 98, 176, 30, -8],
  [ChatMultipleRegular, 188, 190, 30, 12],
  [MedalRegular, 282, 178, 28, -4],
  [RocketRegular, 50, 270, 30, 18],
  [EmojiLaughRegular, 142, 264, 26, -6],
  [BoardGamesRegular, 228, 276, 30, 8],
  [MicRegular, 318, 262, 24, -12],
  [SendRegular, 4, 330, 22, -20],
  [CrownRegular, 186, 336, 22, 6],
  [TargetArrowRegular, 270, 340, 20, -8],
  [SparkleRegular, 100, 338, 18, 10],
]

const useStyles = makeStyles({
  root: {
    position: 'absolute',
    inset: 0,
    width: '100%',
    height: '100%',
    pointerEvents: 'none',
    color: tokens.colorNeutralForeground1,
    opacity: 0.06,
  },
})

export function ChatPattern() {
  const s = useStyles()
  const id = `reemu-chat-pattern-${useId().replace(/:/g, '')}`
  return (
    <svg className={s.root} aria-hidden focusable="false" data-testid="chat-pattern">
      <defs>
        <pattern id={id} width={TILE} height={TILE} patternUnits="userSpaceOnUse">
          {ITEMS.map(([Icon, x, y, size, rotate], i) => (
            // O ícone tem `width="1em"`: o `fontSize` do grupo dá o tamanho.
            <g
              key={i}
              transform={`translate(${x} ${y}) rotate(${rotate} ${size / 2} ${size / 2})`}
              fontSize={size}
            >
              <Icon />
            </g>
          ))}
        </pattern>
      </defs>
      <rect width="100%" height="100%" fill={`url(#${id})`} />
    </svg>
  )
}
