import random
import sys

count = int(sys.argv[1])
random.seed(1)
lines = ['erDiagram']
for index in range(count):
    lines.append(f'  T{index} {{')
    lines.append('    int id PK')
    for column in range(random.randint(3, 8)):
        lines.append(f'    {random.choice(["string", "int", "datetime", "boolean"])} field_{column}')
    lines.append('  }')
for index in range(1, count):
    lines.append(f'  T{random.randrange(max(0, index - 30), index)} ||--o{{ T{index} : has')
    if random.random() < 0.3:
        lines.append(f'  T{random.randrange(index)} ||--o{{ T{index} : owns')
print('\n'.join(lines))
