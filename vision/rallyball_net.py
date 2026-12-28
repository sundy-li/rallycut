"""RallyBall S1617 network: three RGB frames in, one ball heatmap per frame out."""
import torch
from torch import nn

WIDTH = 64


def conv(cin, cout, kernel=3, stride=1, groups=1):
    return nn.Sequential(
        nn.Conv2d(cin, cout, kernel, stride, kernel // 2, groups=groups, bias=False),
        nn.BatchNorm2d(cout), nn.ReLU(),
    )


def block(cin, cout, stride=1):
    return nn.Sequential(conv(cin, cin, stride=stride, groups=cin), conv(cin, cout, 1))


class RallyBall(nn.Module):
    def __init__(self, c=WIDTH):
        super().__init__()
        self.detail = nn.Sequential(conv(9, c), block(c, c))
        self.mid = nn.Sequential(block(c, 2*c, 2), block(2*c, 2*c))
        self.context = nn.Sequential(block(2*c, 4*c, 2), block(4*c, 4*c),
                                     block(4*c, 4*c), conv(4*c, 2*c, 1))
        self.up = nn.Upsample(scale_factor=2, mode='nearest')
        self.fuse = block(2*c, c)
        self.head = nn.Sequential(block(2*c, c), nn.Conv2d(c, 3, 1))

    def logits(self, frames):
        detail = self.detail(frames)
        mid = self.mid(detail)
        features = self.fuse(mid + self.up(self.context(mid)))
        return self.head(torch.cat((detail, self.up(features)), dim=1))

    def forward(self, frames):
        return torch.sigmoid(self.logits(frames))
