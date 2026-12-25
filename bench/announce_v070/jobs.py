import json

R = '/tmp/eel-v070'
O = f'{R}/out/bench'
prisma = f'{R}/node/prisma'
drizzle = f'{R}/node/drizzle'
home = {'HOME': f'{R}/home', 'PUPPETEER_CACHE_DIR': f'{R}/chrome', 'CHECKPOINT_DISABLE': '1'}
url = 'postgresql://x@localhost/x'
prisma_env = {**home, 'PATH': f'{prisma}/node_modules/.bin:/opt/homebrew/opt/node@24/bin:/usr/bin:/bin',
              **{k: url for k in ['DATABASE_URL', 'DATABASE_DIRECT_URL', 'NEXT_PRIVATE_DATABASE_URL', 'NEXT_PRIVATE_DIRECT_DATABASE_URL']}}
drizzle_env = {**home, 'NODE_PATH': f'{drizzle}/node_modules', 'PATH': '/opt/homebrew/opt/node@24/bin:/usr/bin:/bin'}
jobs = []


def eel(name, folder):
    out = f'{O}/{name}-eel.svg'
    jobs.append({'id': f'{name}/eel', 'argv': [f'{R}/dl/macos-arm64/eel', f'{R}/repos/{folder}', '-o', out], 'cwd': R, 'out': out, 'single_process': True})


for name in ['documenso', 'cal.com']:
    eel(name, f'{name}/packages/prisma/migrations')
    for kind, suffix in [('mmdc', '-mmdc.svg'), ('v13', '-v13.svg'), ('mmd', '.mmd')]:
        jobs.append({'id': f'{name}/generator-{kind}', 'argv': [f'{prisma}/node_modules/.bin/prisma', 'generate', '--schema', f'{name}-{kind}.prisma'],
                     'cwd': prisma, 'env': prisma_env, 'out': f'{R}/out/{name}{suffix}', 'single_process': False})
for name, folder, schema, dialect in [('openstatus', 'openstatus/packages/db/drizzle', './openstatus-schema/index.ts', 'sqlite'),
                                      ('starter', 'Next-js-Boilerplate/migrations', './starter-schema.ts', 'pg')]:
    eel(name, folder)
    out = f'{O}/{name}-dbml.svg'
    jobs.append({'id': f'{name}/dbml', 'argv': ['/bin/sh', f'{drizzle}/run.sh', schema, dialect, out], 'cwd': drizzle, 'env': drizzle_env, 'out': out, 'single_process': False})
json.dump(jobs, open(f'{R}/harness/jobs.json', 'w'), indent=1)
