def shortest_path(grid, start, goal):
    queue = [start]
    previous = {start: start}
    for cell in queue:
        if cell == goal:
            path = []
            while cell != start:
                path.append(cell)
                cell = previous[cell]
            path.append(start)
            path.reverse()
            return path
        x, y = cell
        for dx, dy in [(1, 0), (-1, 0), (0, 1), (0, -1)]:
            nx, ny = x + dx, y + dy
            if (0 <= nx < len(grid[0]) and 0 <= ny < len(grid)
                    and grid[ny][nx] != "#" and (nx, ny) not in previous):
                previous[(nx, ny)] = cell
                queue.append((nx, ny))
    return None

grid = [[".", "#", "."], [".", "#", "."], [".", ".", "."]]
path = shortest_path(grid, (0, 0), (2, 0))
print(len(path), path[2])
