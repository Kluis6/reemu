import { describe, expect, it } from 'vitest'
import {
  composeMessageBody,
  fileNameOf,
  imageMarkdown,
  isChatImagePath,
  isChatImageUrl,
  parseMessageBody,
  withImageLabels,
} from './chatImages'

const IMG = 'https://cdn.alvanista.com/content-images/0c7e/1764460000-ab12cd34-rs.webp'

describe('isChatImageUrl', () => {
  it('aceita só o CDN do Alvanista, em https, na pasta de conteúdo', () => {
    expect(isChatImageUrl(IMG)).toBe(true)
    expect(isChatImageUrl(IMG.replace('https:', 'http:'))).toBe(false)
    expect(isChatImageUrl('https://evil.example/content-images/x.png')).toBe(false)
    expect(isChatImageUrl('https://cdn.alvanista.com/avatars/x.png')).toBe(false)
    expect(isChatImageUrl('https://cdn.alvanista.com.evil.example/content-images/x.png')).toBe(false)
    expect(isChatImageUrl('https://user:pw@cdn.alvanista.com/content-images/x.png')).toBe(false)
    expect(isChatImageUrl('https://cdn.alvanista.com:8443/content-images/x.png')).toBe(false)
    expect(isChatImageUrl('not a url')).toBe(false)
  })
})

describe('parseMessageBody', () => {
  it('separa texto e imagem, sem linha vazia entre eles', () => {
    expect(parseMessageBody(`olha isso\n![Imagem](${IMG})`)).toEqual([
      { type: 'text', value: 'olha isso' },
      { type: 'image', alt: 'Imagem', url: IMG },
    ])
  })

  it('só imagem vira uma parte só', () => {
    expect(parseMessageBody(`![](${IMG})`)).toEqual([{ type: 'image', alt: '', url: IMG }])
  })

  it('markdown para fora do Alvanista fica como texto', () => {
    const body = 'veja ![x](https://evil.example/track.gif) aqui'
    expect(parseMessageBody(body)).toEqual([{ type: 'text', value: body }])
  })

  it('texto puro continua um trecho só', () => {
    expect(parseMessageBody('  oi  ')).toEqual([{ type: 'text', value: 'oi' }])
    expect(parseMessageBody('')).toEqual([])
  })
})

describe('prévia e montagem', () => {
  it('troca a imagem por um marcador nas prévias', () => {
    expect(withImageLabels(`oi ![Imagem](${IMG})`, 'Imagem').replace(/\s+/g, ' ').trim()).toBe(
      'oi \u{1F4F7} Imagem',
    )
    const foreign = '![x](https://evil.example/a.png)'
    expect(withImageLabels(foreign, 'Imagem')).toBe(foreign)
  })

  it('monta o texto como o site: o texto primeiro, a imagem embaixo', () => {
    expect(composeMessageBody('  oi ', { url: IMG, alt: 'Imagem' })).toBe(`oi\n![Imagem](${IMG})`)
    expect(composeMessageBody('', { url: IMG, alt: 'Imagem' })).toBe(`![Imagem](${IMG})`)
    expect(composeMessageBody(' só texto ', null)).toBe('só texto')
    expect(imageMarkdown(IMG, 'a [b]\nc')).toBe(`![a  b  c](${IMG})`)
  })

  it('o arquivo arrastado precisa ter extensão de imagem', () => {
    expect(isChatImagePath('C:\\Users\\kess\\Pictures\\print.PNG')).toBe(true)
    expect(isChatImagePath('/home/kess/foto.webp')).toBe(true)
    expect(isChatImagePath('C:\\roms\\game.sfc')).toBe(false)
    expect(fileNameOf('C:\\Users\\kess\\Pictures\\print.png')).toBe('print.png')
  })
})
