from pathlib import Path
import sys
import unittest

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from hotspots import Hotspots
from neural_analysis import TrackingStage
from shot_boundary import ShotSnapshot

LAMP=(.5,.2,.9)


class HotspotTests(unittest.TestCase):
    """The first three cases mirror engine/core/src/hotspots.rs."""
    def test_repeated_spot_is_suppressed(self):
        spots=Hotspots(count=3)
        self.assertEqual([len(spots.filter(i*.033,[LAMP])) for i in range(6)],[1,1,1,0,0,0])

    def test_moving_ball_is_kept(self):
        spots=Hotspots(count=3)
        for i in range(30):
            self.assertEqual(len(spots.filter(i*.033,[(.1+i*10/960,.5,.9)])),1)

    def test_quiet_spot_is_released(self):
        spots=Hotspots(window=1.,count=3)
        for i in range(5):spots.filter(i*.033,[LAMP])
        self.assertEqual(len(spots.filter(2.,[LAMP])),1)

    def test_tracking_stage_drops_the_lamp_and_keeps_the_ball(self):
        stage=TrackingStage(10.)
        shot=ShotSnapshot(0,0.,(),(),'unavailable')
        for i in range(40):
            ball=(.1+i*.02,.5,.9)
            candidates=stage.observe(i*.033,shot,[LAMP,ball])
            self.assertIn((ball[0]*960,ball[1]*540,.9),candidates)
        self.assertEqual(len(candidates),1)


if __name__=='__main__':
    unittest.main()
