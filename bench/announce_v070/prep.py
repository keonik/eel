import re, sys

source, target, renderer, output = sys.argv[1:5]
text = re.sub(r'(?ms)^generator \w+ \{.*?^\}\n', '', open(source).read())
line = f'  renderer = "{renderer}"\n' if renderer != 'default' else ''
text = re.sub(r'(?ms)^view \w+ \{.*?^\}\n', '', text)
open(target, 'w').write(f'generator erd {{\n  provider = "prisma-erd-generator"\n{line}  output   = "{output}"\n  ignoreEnums = true\n}}\n\n' + text)
