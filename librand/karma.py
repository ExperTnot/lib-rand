import math
import random


class KarmicSampler:
    """Weighted sampling without replacement.

    Two strategies:
      - "time": weight recovers over time around a configurable half-life.
      - "pool": the most recent picks (by rank) are pushed out; weight ramps
        back to full at the edge of the window.
    """

    def __init__(self, mode="pool", half_life_hours=6.0, pool_window=50,
                 popularity_penalty=0.02, rng=None):
        self.mode = mode if mode in ("pool", "time") else "pool"
        self.half_life_hours = float(half_life_hours)
        self.pool_window = max(1, int(pool_window))
        self.popularity_penalty = popularity_penalty
        self.recent_ranks = {}
        self.rng = rng or random.Random()

    def set_recent_ranks(self, ranks):
        self.recent_ranks = dict(ranks)

    def _base_weight(self, item, now):
        if self.mode == "time":
            age_hours = max(0.0, (now - item.last_picked) / 3600.0)
            x = age_hours / self.half_life_hours - 1.0
            freshness = 1.0 / (1.0 + math.exp(-4.0 * x))
            return 0.002 + 0.998 * freshness

        rank = self.recent_ranks.get(item.id)
        if rank is None or rank >= self.pool_window:
            return 1.0
        t = rank / max(1, self.pool_window - 1)
        smoothstep = t * t * (3.0 - 2.0 * t)
        return 0.001 + 0.999 * smoothstep

    def _weight(self, item, now):
        weight = self._base_weight(item, now)
        if self.popularity_penalty > 0 and item.pick_count:
            weight /= 1.0 + self.popularity_penalty * item.pick_count
        return max(weight, 0.0005)

    def sample(self, items, n, now):
        if n <= 0 or not items:
            return []
        pool = list(items)
        weights = [self._weight(it, now) for it in pool]
        picked = []
        for _ in range(min(n, len(pool))):
            roll = self.rng.random() * sum(weights)
            acc = 0.0
            chosen = len(pool) - 1
            for i, w in enumerate(weights):
                acc += w
                if roll <= acc:
                    chosen = i
                    break
            picked.append(pool[chosen])
            pool.pop(chosen)
            weights.pop(chosen)
        return picked
