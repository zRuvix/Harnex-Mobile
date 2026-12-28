import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react'
import { Icon } from '../icons'
import { native } from '../native'
import { cover, go } from '../nav'
import { download, isPicture, picture, share, upload } from '../parts/files'
import { Bare, Deeds, None, Page, Row, Segments, sure, Waits } from '../parts/Ui'
import { Words } from '../parts/Words'
import { act, ask, say } from '../store'
import type { Entry, Id } from '../types'
import { ago, last, size } from '../words'

const Editor = lazy(() => import('../parts/Editor'))

/** A folder of the server. `root` is as far up as it goes. */
export function Browser(at: { root: string; start?: string; project?: Id }) {
  const [root, setRoot] = useState(at.root[0] === '~' ? '' : at.root)
  const [bad, setBad] = useState('')
  useEffect(() => { if (!root) void ask<{ path: string }>('files', { path: at.root }).then((got) => setRoot(got.path), (why: Error) => setBad(why.message)) }, [root, at.root])
  return root ? <Shelf {...at} root={root} /> : bad ? <None icon="folder" title="Nothing in here">{bad}</None> : <Waits />
}

function Shelf({ root, start, project }: { root: string; start?: string; project?: Id }) {
  const [path, setPath] = useState(start ?? root)
  const [begin, setBegin] = useState(start ?? root)
  const [seen, setSeen] = useState<{ path: string; files: Entry[] } | null>(null)
  const [bad, setBad] = useState('')
  const [picked, setPicked] = useState<Entry | null>(null)
  const [adding, setAdding] = useState(false)
  const [moving, setMoving] = useState('')
  const [hidden, setHidden] = useState(false)
  const files = useRef<HTMLInputElement>(null)
  const load = useCallback(() => ask<{ path: string; files: Entry[] }>('files', { path }).then((got) => { setSeen(got); setBad(''); if (path === '~') { setBegin(got.path); setPath(got.path) } }, (why: Error) => setBad(why.message)), [path])
  useEffect(() => { void load() }, [load])
  // Back goes one folder up first.
  const deep = path !== root && path !== begin
  useEffect(() => (deep ? cover(() => setPath((now) => (now.length > root.length ? now.replace(/\/[^/]+\/?$/, '') || '/' : now))) : undefined), [deep, path, root])
  const at = (name: string) => `${path === '/' ? '' : path}/${name}`
  const parts = path.slice(root.length).split('/').filter(Boolean)
  const open = (entry: Entry) => (entry.folder ? setPath(at(entry.name)) : go({ page: 'file', path: at(entry.name), project }))
  const make = async (folder: boolean) => { const yes = await sure({ title: folder ? 'New folder' : 'New file', field: { name: 'Name', hint: folder ? 'images' : 'index.html', code: true }, yes: 'Make it' }); if (!yes) return; const done = await act(folder ? 'file.folder' : 'file.save', folder ? { path: at(yes.text) } : { path: at(yes.text), text: '' }); if (done !== undefined) { void load(); if (!folder) go({ page: 'file', path: at(yes.text), project }) } }
  const shown = seen?.files.filter((file) => hidden || !file.name.startsWith('.') || ['.env', '.gitignore'].includes(file.name)) ?? []
  const secret = (seen?.files.length ?? 0) - (seen?.files.filter((file) => !file.name.startsWith('.') || ['.env', '.gitignore'].includes(file.name)).length ?? 0)
  return <div className="part">
    <nav className="crumbs" aria-label="Folder"><button type="button" onClick={() => setPath(root)}>{root === '/' ? 'Server' : last(root)}</button>{parts.map((part, i) => <span key={i} style={{ display: 'contents' }}><Icon name="right" size={10} /><button type="button" onClick={() => setPath(`${root === '/' ? '' : root}/${parts.slice(0, i + 1).join('/')}`)}>{part}</button></span>)}<span style={{ flex: 1 }} /><Bare icon="plus" label="Add something here" size={20} onClick={() => setAdding(true)} /></nav>
    <div className="scroll">
      {moving && <p className="soft" style={{ padding: '0 6px 10px' }} role="status">{moving}</p>}
      {bad ? <None icon="folder" title="This folder cannot be opened">{bad}</None> : !seen ? <Waits /> : !shown.length ? <None icon="folder" title="Nothing in here" /> : <div className="rows">{shown.map((file) => <Row key={file.name} icon={file.folder ? 'folder' : isPicture(file.name) ? 'picture' : 'file'} title={file.name} about={file.folder ? undefined : `${size(file.size)}, ${ago(file.at)}`} onClick={() => open(file)} more={() => setPicked(file)} end={<span className="row-end">{file.link ? 'link' : ''}</span>} />)}</div>}
      {!bad && secret > 0 && <button type="button" className="did-key" style={{ padding: '6px 6px 0' }} onClick={() => setHidden(!hidden)}><span>{hidden ? 'Leave hidden ones out' : `Show ${secret} hidden`}</span></button>}
      {!!shown.length && <p className="about">Press and hold one for more.</p>}
    </div>
    <input ref={files} type="file" multiple hidden onChange={(event) => { void upload([...event.target.files ?? []], path, seen?.files.map((file) => file.name) ?? [], setMoving).then(load); event.target.value = '' }} />
    <Deeds open={adding} onClose={() => setAdding(false)} title={`In ${last(path)}`} all={[{ icon: 'file', name: 'New file', run: () => void make(false) }, { icon: 'folder', name: 'New folder', run: () => void make(true) }, { icon: 'upload', name: 'Send files from this phone', run: () => files.current?.click() }, { icon: 'terminal', name: 'Terminal here', run: () => go({ page: 'terminal', folder: path }) }]} />
    <Deeds open={!!picked} onClose={() => setPicked(null)} title={picked?.name ?? ''} all={picked ? [
      !picked.folder && { icon: 'share', name: 'Share', about: 'With another app on this phone', run: () => void share(at(picked.name), setMoving) },
      !picked.folder && { icon: 'download', name: 'Save on this phone', run: () => void download(at(picked.name), setMoving) },
      { icon: 'copy', name: 'Copy its path', run: () => { native.copy(at(picked.name)); say('Copied') } },
      { icon: 'pen', name: 'Rename or move', run: () => void sure({ title: 'Rename or move', field: { name: 'New path', value: at(picked.name), code: true }, yes: 'Move' }).then(async (yes) => { if (yes && await act('file.rename', { path: at(picked.name), to: yes.text.startsWith('/') ? yes.text : at(yes.text) }) !== undefined) void load() }) },
      { icon: 'trash', name: 'Delete', danger: true, run: () => void sure({ title: `Delete ${picked.name}?`, text: picked.folder ? 'The folder and everything in it are deleted for good.' : 'The file is deleted for good.', yes: 'Delete', danger: true }).then(async (yes) => { if (yes && await act('file.delete', { path: at(picked.name) }) !== undefined) void load() }) },
    ] : []} />
  </div>
}

export const FolderPage = ({ path, start }: { path: string; start?: string }) => <Page title="Files" about={path === '/' ? 'Of the whole server' : 'Of this chat'} flat><Browser root={path} start={start} /></Page>

interface TextFile { text: string; size: number; at: number; cut: boolean }
export function FilePage({ path }: { path: string }) {
  const [file, setFile] = useState<TextFile | null>()
  const [src, setSrc] = useState<string | null>(null)
  const [bad, setBad] = useState('')
  const [text, setText] = useState('')
  const [edit, setEdit] = useState(false)
  const [view, setView] = useState<'read' | 'text'>('read')
  const [moving, setMoving] = useState('')
  const page = /\.(md|markdown)$/i.test(path)
  const load = useCallback(async () => {
    if (isPicture(path) && !/\.svg$/i.test(path)) { const about = await ask<{ size: number }>('file.piece', { path, from: 0 }).catch((why: Error) => { setBad(why.message); return null }); if (about) setSrc(await picture(path, about.size)); setFile(null); return }
    await ask<TextFile | null>('file', { path }).then((got) => { setFile(got); setText(got?.text ?? ''); setEdit(false) }, (why: Error) => setBad(why.message))
  }, [path])
  useEffect(() => { void load() }, [load])
  const changed = !!file && text !== file.text
  const leave = useRef(changed)
  leave.current = changed
  useEffect(() => (edit ? cover(() => { if (!leave.current) return setEdit(false); void sure({ title: 'Leave without saving?', text: 'What you changed here is lost.', yes: 'Leave it', danger: true }).then((yes) => { if (yes) { setText(file!.text); setEdit(false) } }) }) : undefined), [edit, file])
  const save = async () => { const at = await act<number>('file.save', { path, text, at: file!.at }); if (at !== undefined) { setFile({ ...file!, text, at, size: new Blob([text]).size }); setEdit(false); native.buzz('yes'); say('Saved') } }
  return <Page title={last(path)} about={moving || (file ? size(file.size) : '')} flat keys={<>
    {file && !file.cut && (edit ? <Bare icon="save" label="Save" disabled={!changed} pressed={changed} onClick={() => void save()} /> : <Bare icon="pen" label="Edit" onClick={() => { setView('text'); setEdit(true) }} />)}
 {!edit && <Bare icon="share" label="Share" onClick={() => void share(path, setMoving)} />}
    <Bare icon="download" label="Save on this phone" onClick={() => void download(path, setMoving)} />
  </>}>
    {bad ? <None icon="file" title="This cannot be opened">{bad}</None> : src ? <div className="picture"><img src={src} alt={last(path)} /></div> : file === undefined ? <Waits /> : file === null ? <None icon="file" title="Not a text">Save it on your phone to look at it with another app.</None> : <>
      {page && !edit && <div className="part-tabs"><Segments label="How to show it" value={view} onChange={setView} all={[{ id: 'read', name: 'Read' }, { id: 'text', name: 'Text' }]} /></div>}
      {page && view === 'read' && !edit ? <div className="scroll"><Words text={text} /></div> : <Suspense fallback={<Waits />}><Editor key={`${edit}${file.at}`} path={path} text={text} edit={edit} onChange={setText} /></Suspense>}
      {file.cut && <p className="about" style={{ padding: 14 }}>Only its start is shown. It is too large to be edited here.</p>}
    </>}
  </Page>
}
