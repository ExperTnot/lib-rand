def parse_query(text):
    """Split a query into OR-groups of AND-terms:  'a b | c' -> [['a','b'],['c']]."""
    groups = []
    for raw_group in (text or "").split("|"):
        terms = raw_group.split()
        if terms:
            groups.append(terms)
    return groups


def matches_query(title, path, groups, ignore_case):
    if not groups:
        return True
    hay = f"{title} {path}"
    if ignore_case:
        hay = hay.lower()
        groups_needles = [[t.lower() for t in group] for group in groups]
    else:
        groups_needles = groups
    return any(all(t in hay for t in needles) for needles in groups_needles)
