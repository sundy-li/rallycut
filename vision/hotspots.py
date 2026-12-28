"""Drop ball candidates at spots that keep lighting up: lamps, reflections, resting balls.

Same rule and constants as the desktop engine (engine/core/src/hotspots.rs). A
candidate is dropped when, within the last WINDOW seconds, at least COUNT
distinct earlier frames had a candidate in its 3x3 grid neighbourhood. Every
candidate, kept or dropped, is remembered, so a spot stays suppressed while it
keeps firing.
"""
import math
from collections import deque

VERSION='hotspots-v1'
CELL=6.0      # px in the 960x540 tracking space
WINDOW=30.0   # seconds
COUNT=12      # distinct frames


class Hotspots:
    def __init__(self,cell=CELL,window=WINDOW,count=COUNT):
        self.cell=cell;self.window=window;self.count=count;self.cells={}

    def _key(self,point):
        return math.floor(point[0]*960/self.cell),math.floor(point[1]*540/self.cell)

    def filter(self,timestamp,raw):
        """Call once per scored frame, in time order; raw is [(x,y,score)] normalized."""
        since=timestamp-self.window
        keep=[]
        for point in raw:
            gx,gy=self._key(point);seen=set()
            for dx in (-1,0,1):
                for dy in (-1,0,1):
                    times=self.cells.get((gx+dx,gy+dy))
                    if times:
                        while times and times[0]<since:times.popleft()
                        seen.update(times)
            if len(seen)<self.count:keep.append(point)
        for point in raw:self.cells.setdefault(self._key(point),deque()).append(timestamp)
        if len(self.cells)>4096:
            self.cells={key:times for key,times in self.cells.items() if times and times[-1]>=since}
        return keep
