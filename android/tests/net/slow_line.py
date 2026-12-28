#!/usr/bin/env python3
"""A bad line: slow, uneven, and if wanted it breaks. slow_line.py LISTEN TO KB_PER_SECOND DELAY_MS [BREAK_AFTER_KB]"""
import asyncio, random, sys

listen, to, rate, delay = int(sys.argv[1]), int(sys.argv[2]), float(sys.argv[3]) * 1024, float(sys.argv[4]) / 1000
breaks = float(sys.argv[5]) * 1024 if len(sys.argv) > 5 else 0


async def pump(reader, writer, end):
    queue = asyncio.Queue(64)
    clock = asyncio.get_event_loop().time

    async def send():
        while (piece := await queue.get()) is not None:
            await asyncio.sleep(max(0, piece[0] - clock()))
            writer.write(piece[1])
            await writer.drain()

    sender, seen, limit = asyncio.create_task(send()), 0, breaks * random.uniform(0.7, 1.3)
    try:
        while piece := await reader.read(random.choice([1, 200, 1400, 1400, 4096])):
            seen += len(piece)
            if limit and seen > limit:
                break
            await asyncio.sleep(len(piece) / rate)
            await queue.put((clock() + delay * random.uniform(0.6, 1.8), piece))
    except OSError:
        pass
    end.set()
    sender.cancel()


async def one(reader, writer):
    try:
        far_reader, far_writer = await asyncio.open_connection("127.0.0.1", to, limit=65536)
    except OSError:
        return writer.close()
    end = asyncio.Event()
    tasks = [asyncio.create_task(pump(reader, far_writer, end)), asyncio.create_task(pump(far_reader, writer, end))]
    await end.wait()
    await asyncio.sleep(0.3)
    for each in tasks:
        each.cancel()
    for each in (writer, far_writer):
        each.transport.abort()


async def main():
    async with await asyncio.start_server(one, "127.0.0.1", listen, limit=65536) as server:
        await server.serve_forever()

asyncio.run(main())
