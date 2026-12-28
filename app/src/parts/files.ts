/** Files on their way between the phone and the server, piece by piece. */
import { native } from '../native'
import { act, say, steady } from '../store'
import { last } from '../words'
import { letters, piece as pieceOf } from './give'
import { sure } from './Ui'

/** `there` are the names that are taken in that folder. */
export async function upload(files: File[], folder: string, there: string[], tell: (words: string) => void) {
  let good = 0
  for (const file of files) {
    if (there.includes(file.name) && !(await sure({ title: `Replace ${file.name}?`, text: 'There is one with this name already.', yes: 'Replace', danger: true }))) continue
    const path = `${folder.replace(/\/$/, '')}/${file.name}`
    let at = 0
    try {
      do {
        tell(file.size ? `${file.name}, ${Math.round((at / file.size) * 100)}%` : file.name)
        const bytes = await pieceOf(file, at)
        if (!bytes.length && file.size > at) throw new Error('The phone could not read it')
        await steady('file.put', { path, from: at, data: letters(bytes), last: at + bytes.length >= file.size })
        at += bytes.length
      } while (at < file.size)
      good++
    } catch (why) { say(`${file.name}: ${(why as Error).message}`, true) }
  }
  tell('')
  if (good) say(good === 1 ? 'The file is on your server' : `${good} files are on your server`)
}

interface Piece { data: string; next: number; size: number }
export async function download(path: string, tell: (words: string) => void) {
  const name = last(path)
  let at = 0
  const parts: string[] = []
  const id = native.save?.open(name, '')
  if (native.save && !id) return say('The phone did not let the app save a file', true)
  try {
    for (;;) {
      const piece = await steady<Piece>('file.piece', { path, from: at })
      if (native.save) { if (!native.save.write(id!, piece.data)) throw new Error('The phone could not write the file. Is it full?') } else parts.push(piece.data)
      at = piece.next
      tell(`${name}, ${piece.size ? Math.round((at / piece.size) * 100) : 100}%`)
      if (at >= piece.size) break
    }
    if (native.save) say(`Saved in ${native.save.close(id!, true)}`)
    else { const link = document.createElement('a'); link.href = URL.createObjectURL(new Blob(parts.map((part) => Uint8Array.from(atob(part), (letter) => letter.charCodeAt(0))))); link.download = name; link.click(); say('Saved') }
  } catch (why) { native.save?.close(id!, false); say((why as Error).message, true) }
  tell('')
}

/** Fetches a file and hands it to an app of this phone, like a mail or a messenger. It gets no public address. */
export async function share(path: string, tell: (words: string) => void) {
  const name = last(path), give = native.give
  if (!give) return download(path, tell)
  const id = give.open(name)
  if (!id) return say('The phone has no room for this file', true)
  let at = 0
  try {
    for (;;) {
      const piece = await steady<Piece>('file.piece', { path, from: at })
      if (!give.write(id, piece.data)) throw new Error('The phone could not write the file. Is it full?')
      at = piece.next
      tell(`${name}, ${piece.size ? Math.round((at / piece.size) * 100) : 100}%`)
      if (at >= piece.size) break
    }
    give.close(id, true)
  } catch (why) { give.close(id, false); say((why as Error).message, true) }
  tell('')
}

/** A picture on the server, whole. */
export async function picture(path: string, size: number) {
  if (size > 12_000_000) return null
  let at = 0
  const parts: Uint8Array<ArrayBuffer>[] = []
  for (;;) {
    const piece = await act<Piece>('file.piece', { path, from: at })
    if (!piece) return null
    parts.push(Uint8Array.from(atob(piece.data), (letter) => letter.charCodeAt(0)))
    at = piece.next
    if (at >= piece.size) break
  }
  const kind = path.toLowerCase().split('.').pop()!
  return URL.createObjectURL(new Blob(parts, { type: `image/${kind === 'svg' ? 'svg+xml' : kind === 'jpg' ? 'jpeg' : kind}` }))
}
export const isPicture = (path: string) => /\.(png|jpe?g|gif|webp|svg|avif|ico|bmp)$/i.test(path)
