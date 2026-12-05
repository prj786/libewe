import sys
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
src, out, w = sys.argv[1], sys.argv[2], int(sys.argv[3])
f = TTFont(src); f.flavor = None
inst = instantiateVariableFont(f, {"wght": w}, updateFontNames=False)
inst["OS/2"].usWeightClass = w
inst.save(out)
