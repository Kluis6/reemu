import { describe, expect, it } from 'vitest'
import { encodeQrMatrix, qrMatrixToSvgPath } from './qrCode'

describe('qrCode', () => {
  it('encodes short and PIN-annotated LAN URLs with valid finder patterns and dark module', () => {
    const matrix = encodeQrMatrix('http://192.168.0.244:47990/gamepad?pin=4821')
    expect(matrix.version).toBeGreaterThanOrEqual(3)
    expect(matrix.size).toBe(17 + matrix.version * 4)

    // Canto superior-esquerdo: finder 7x7 com borda escura e centro 3x3 escuro
    for (let i = 0; i < 7; i++) {
      expect(matrix.modules[0][i]).toBe(true)
      expect(matrix.modules[6][i]).toBe(true)
      expect(matrix.modules[i][0]).toBe(true)
      expect(matrix.modules[i][6]).toBe(true)
    }
    for (let r = 2; r <= 4; r++) {
      for (let c = 2; c <= 4; c++) {
        expect(matrix.modules[r][c]).toBe(true)
      }
    }
    // Separador branco em volta do finder superior-esquerdo
    for (let i = 0; i < 8; i++) {
      expect(matrix.modules[7][i]).toBe(false)
      expect(matrix.modules[i][7]).toBe(false)
    }
    // Dark module fixo da especificação ISO/IEC 18004 em (4*V + 9, 8) = (size - 8, 8)
    expect(matrix.modules[matrix.size - 8][8]).toBe(true)
  })

  it('produces deterministic SVG path with quiet zone', () => {
    const a = qrMatrixToSvgPath(encodeQrMatrix('http://192.168.1.10:47990/tv'), 2)
    const b = qrMatrixToSvgPath(encodeQrMatrix('http://192.168.1.10:47990/tv'), 2)
    expect(a.viewBoxSize).toBe(b.viewBoxSize)
    expect(a.path).toBe(b.path)
    expect(a.path.startsWith('M')).toBe(true)
  })

  it('rejects payloads exceeding compact QR capacity', () => {
    expect(() => encodeQrMatrix('x'.repeat(200))).toThrow()
  })
})
