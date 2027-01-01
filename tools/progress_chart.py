"""Draws assets/progress.png, the progress chart of the README.

Run from the root of the repository (needs matplotlib). When the published
figure changes, add its date and value to C.
"""
import matplotlib; matplotlib.use("Agg")
import matplotlib.pyplot as plt, matplotlib.dates as md
from datetime import datetime as D
p=lambda s:D.strptime(s,"%Y-%m-%d %H:%M")
def S(day,t): return [(p(day+" "+a),b) for a,b in (x.split("=") for x in t.split())]
A=S("2026-11-27","14:07=34 14:43=39 14:45=43 15:32=50 16:00=56 16:06=61 16:36=63 18:11=67 19:04=70 19:56=71 21:13=74 22:02=77 22:53=80 23:14=83 23:33=84")+S("2026-11-28","00:45=87 00:48=89 02:03=90 02:22=88 03:36=92 13:56=94 17:49=96")
B=S("2026-12-01","07:41=83")+S("2026-12-16","08:32=87")+S("2026-12-28","06:09=88")+S("2026-12-29","13:08=88")
C=S("2026-12-30","01:09=80")+S("2026-12-31","11:07=83")+S("2027-01-01","02:27=84 12:54=85")
ink,mut,grid,blue,bg="#0b0b0b","#52514e","#e1e0d9","#2a78d6","#fcfcfb"
plt.rcParams["font.family"]=["Segoe UI","DejaVu Sans"]
f,ax=plt.subplots(1,3,sharey=True,figsize=(13,6.2),facecolor=bg)
f.subplots_adjust(left=.05,right=.975,top=.70,bottom=.16,wspace=.09)
T=[("1. Features that work","27 and 28 November 2026","A feature counts as soon as it works"),
("2. Features, stricter count","1 to 29 December 2026","Leaves room for what is not checked yet"),
("3. Behaviour rules","Since 30 December 2026","Share of FileMaker Pro's rules followed")]
fmt=[("%d %b %H:%M",md.HourLocator(byhour=[16,0,8,16])),("%d %b",md.DayLocator(bymonthday=[2,9,16,23])),("%d %b",md.DayLocator())]
lab=[{0,6,12,19,21},{0,1,3},{0,1,2,3}]
for i,(a,d) in enumerate(zip(ax,(A,B,C))):
    x=[float(md.date2num(t)) for t,_ in d]; y=[float(v) for _,v in d]
    a.set_facecolor(bg); a.step(x,y,where="post",color=blue,lw=2)
    a.plot(x,y,"o",color=blue,ms=8 if i else 6,mec=bg,mew=1.5 if i else 0)
    for k in lab[i]:
        a.annotate(f"{int(y[k])} %",(x[k],y[k]),xytext=(0,-22 if i==0 and k==0 else 10),textcoords="offset points",ha="right" if i==0 and k in(6,12) else "center",color=ink,fontsize=12,fontweight="bold" if k==len(d)-1 else "normal")
    w=x[-1]-x[0]; a.set_xlim(x[0]-w*.1,x[-1]+w*.1); a.set_ylim(0,105)
    a.xaxis.set_major_locator(fmt[i][1]); a.xaxis.set_major_formatter(md.DateFormatter(fmt[i][0]))
    a.set_yticks(range(0,101,20)); a.yaxis.set_major_formatter(lambda v,_:f"{int(v)} %")
    a.grid(axis="y",color=grid,lw=1); a.set_axisbelow(True); a.tick_params(length=0,colors=mut,labelsize=10)
    for s in a.spines.values(): s.set_visible(False)
    a.spines["bottom"].set_visible(True); a.spines["bottom"].set_color("#c3c2b7")
    for dy,t,c,z,b in((54,T[i][0],ink,13,"bold"),(35,T[i][1],mut,11,"normal"),(17,T[i][2],mut,11,"normal")):
        a.annotate(t,(0,1),xycoords="axes fraction",xytext=(0,dy),textcoords="offset points",color=c,fontsize=z,fontweight=b)
f.text(.02,.935,"BaseCraft's progress to 1.0",fontsize=19,fontweight="bold",color=ink)
f.text(.02,.885,"The figure went down twice because the way of counting became stricter.",fontsize=12.5,color=mut)
f.text(.02,.035,"Figures published in the README, rounded estimates. Each part has its own time scale, and percentages do not compare from one part to another.",fontsize=10,color=mut)
f.savefig("assets/progress.png",dpi=150,facecolor=bg)
