/** Filled icons from reicon.dev. Always drawn bare: never on a tile, a circle or a chip. */
import type { ComponentType } from 'react'
import type { IconProps } from 'reicon-react/createIcon'
import ChevronLeft from 'reicon-react/icons/ChevronLeft'
import ChevronRight from 'reicon-react/icons/ChevronRight'
import ChevronDown from 'reicon-react/icons/ChevronDown'
import ChevronUp from 'reicon-react/icons/ChevronUp'
import Check from 'reicon-react/icons/Check'
import Xmark from 'reicon-react/icons/Xmark'
import Plus from 'reicon-react/icons/Plus'
import Minus from 'reicon-react/icons/Minus'
import MoreH from 'reicon-react/icons/MoreH'
import Search from 'reicon-react/icons/Search'
import ChatRound from 'reicon-react/icons/ChatRound'
import Folder from 'reicon-react/icons/Folder'
import File from 'reicon-react/icons/File'
import Server from 'reicon-react/icons/Server'
import Gear from 'reicon-react/icons/Gear'
import Send from 'reicon-react/icons/Send'
import Stop from 'reicon-react/icons/Stop'
import Paperclip from 'reicon-react/icons/Paperclip'
import Image from 'reicon-react/icons/Image'
import Copy from 'reicon-react/icons/Copy'
import Trash7 from 'reicon-react/icons/Trash7'
import Pen2 from 'reicon-react/icons/Pen2'
import Floppy from 'reicon-react/icons/Floppy'
import Download from 'reicon-react/icons/Download'
import Upload from 'reicon-react/icons/Upload'
import TerminalSquare from 'reicon-react/icons/TerminalSquare'
import Code from 'reicon-react/icons/Code'
import Globe from 'reicon-react/icons/Globe'
import Hierarchy from 'reicon-react/icons/Hierarchy'
import ArrowRotate from 'reicon-react/icons/ArrowRotate'
import Undo from 'reicon-react/icons/Undo'
import ArrowUpRight from 'reicon-react/icons/ArrowUpRight'
import Key from 'reicon-react/icons/Key'
import Lock from 'reicon-react/icons/Lock'
import Shield from 'reicon-react/icons/Shield'
import Plug from 'reicon-react/icons/Plug'
import BookOpen from 'reicon-react/icons/BookOpen'
import Bulb from 'reicon-react/icons/Bulb'
import Bell from 'reicon-react/icons/Bell'
import User from 'reicon-react/icons/User'
import Users from 'reicon-react/icons/Users'
import Clock from 'reicon-react/icons/Clock'
import Eye from 'reicon-react/icons/Eye'
import List from 'reicon-react/icons/List'
import Bolt from 'reicon-react/icons/Bolt'
import AlertTriangle from 'reicon-react/icons/AlertTriangle'
import Sparkle from 'reicon-react/icons/Sparkle'
import Gauge from 'reicon-react/icons/Gauge'
import Play from 'reicon-react/icons/Play'
import Archive from 'reicon-react/icons/Archive'
import CheckListNotes from 'reicon-react/icons/CheckListNotes'
import Cpu from 'reicon-react/icons/Cpu'
import Chart from 'reicon-react/icons/Chart'
import Mobile from 'reicon-react/icons/Mobile'
import Power from 'reicon-react/icons/Power'
import Maximize from 'reicon-react/icons/Maximize'
import Tuning from 'reicon-react/icons/Tuning'
import Link from 'reicon-react/icons/Link'
import Github from 'reicon-react/icons/Github'
import Microchip from 'reicon-react/icons/Microchip'
import Database from 'reicon-react/icons/Database'
import Activity from 'reicon-react/icons/Activity'
import Rocket from 'reicon-react/icons/Rocket'
import Keyboard from 'reicon-react/icons/Keyboard'
import HelpCircle from 'reicon-react/icons/HelpCircle'
import TimeBack from 'reicon-react/icons/TimeBack'
import Home from 'reicon-react/icons/Home'
import Pause from 'reicon-react/icons/Pause'
import CalendarDays from 'reicon-react/icons/CalendarDays'
import Share from 'reicon-react/icons/Share'
import Hand from 'reicon-react/icons/Hand'
import TransferH from 'reicon-react/icons/TransferH'
import Copy3 from 'reicon-react/icons/Copy3'
import Window from 'reicon-react/icons/Window'
import Desktop from 'reicon-react/icons/Desktop'
import Login from 'reicon-react/icons/Login'
import Logout from 'reicon-react/icons/Logout'
import Box from 'reicon-react/icons/Box'
import Repeat from 'reicon-react/icons/Repeat'
import Timer from 'reicon-react/icons/Timer'
import Layers from 'reicon-react/icons/Layers'
import ChatDots from 'reicon-react/icons/ChatDots'
import Cursor from 'reicon-react/icons/Cursor'
import { LOGOS, type Logo } from './logos'

const ICONS = {
  back: ChevronLeft, right: ChevronRight, down: ChevronDown, up: ChevronUp, check: Check, close: Xmark, plus: Plus, minus: Minus, more: MoreH, search: Search, chat: ChatRound, folder: Folder, file: File, server: Server, gear: Gear, send: Send, stop: Stop, clip: Paperclip, picture: Image, copy: Copy, trash: Trash7, pen: Pen2, save: Floppy, download: Download, upload: Upload, terminal: TerminalSquare, code: Code, globe: Globe, branch: Hierarchy, reload: ArrowRotate, undo: Undo, out: ArrowUpRight, key: Key, lock: Lock, shield: Shield, plug: Plug, book: BookOpen, bulb: Bulb, bell: Bell, user: User, team: Users, clock: Clock, eye: Eye, list: List, bolt: Bolt, alert: AlertTriangle, sparkle: Sparkle, speed: Gauge, play: Play, archive: Archive, tasks: CheckListNotes, cpu: Cpu, chart: Chart, phone: Mobile, power: Power, fit: Maximize, sliders: Tuning, link: Link, github: Github, memory: Microchip, disk: Database, net: Activity, rocket: Rocket, keyboard: Keyboard, question: HelpCircle, reset: TimeBack, home: Home, pause: Pause, calendar: CalendarDays, share: Share, hand: Hand, swap: TransferH, tabs: Copy3, window: Window, desktop: Desktop, login: Login, logout: Logout, box: Box, repeat: Repeat, timer: Timer, layers: Layers, history: ChatDots, cursor: Cursor,
} satisfies Record<string, ComponentType<IconProps>>

export type IconName = keyof typeof ICONS
export function Icon({ name, size = 20 }: { name: IconName; size?: number }) {
  const Drawing = ICONS[name]
  return <Drawing weight="Filled" size={size} className="icon" aria-hidden="true" />
}

const pictures = new Map<string, string>()
/** The logo of a program, as its makers draw it. It keeps its own colors; one without a color is white. */
export function Mark({ icon, name, size = 24 }: { icon: string; name: string; size?: number }) {
  const logo = LOGOS[icon as Logo]
  // Its makers give out no logo to use, so the first letter stands for it.
  if (!logo) return <i className="mark mark-letter" style={{ width: size, height: size, fontSize: size * 0.62 }} aria-hidden="true">{name[0]}</i>
  // Those with names inside would mix them up when there are two on a page, so they are pictures.
  if (logo.body.includes('url(#')) {
    if (!pictures.has(icon)) pictures.set(icon, `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="${logo.box}">${logo.body}</svg>`)}`)
    return <img className="mark" src={pictures.get(icon)} width={size} height={size} alt="" draggable={false} />
  }
  return <svg className="mark" viewBox={logo.box} width={size} height={size} aria-hidden="true" dangerouslySetInnerHTML={{ __html: logo.body }} />
}
