"""Real Windows stdio test. Launch only an isolated background profile."""
import base64, json, shutil, subprocess, sys, time, uuid
from pathlib import Path
root=Path(__file__).resolve().parents[1]
bin=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else root/"build"
fixture_root=root/".preview"
fixture_root.mkdir(exist_ok=True)
if fixture_root.resolve(strict=True) != fixture_root:
    raise RuntimeError("Unexpected preview directory")
tmp=fixture_root/("自动化 验证-"+str(uuid.uuid4()))
tmp.mkdir()
arg="--profile="+str(tmp/"data")
app=subprocess.Popen([bin/"TongyeRust.exe",arg,"--background"],stderr=open(tmp/"err.log","wb"),creationflags=subprocess.CREATE_NO_WINDOW)
assert app.pid
def start():
    return subprocess.Popen([bin/"TongyeRustMcp.exe",arg],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf8",creationflags=subprocess.CREATE_NO_WINDOW)
try:
    for _ in range(100):
        time.sleep(.15)
        assert app.poll() is None,(tmp/"err.log").read_text()
        client=start()
        time.sleep(.1)
        if client.poll() is None:
            client.stdin.write(json.dumps(dict(jsonrpc="2.0",id=0,method="ping"))+"\n")
            client.stdin.flush()
            if client.stdout.readline():break
    n=0
    def msg(name,p={}):
        global n
        n+=1
        client.stdin.write(json.dumps(dict(jsonrpc="2.0",id=n,method=name,params=p))+"\n")
        client.stdin.flush()
        line=client.stdout.readline()
        assert line,client.stderr.read() if client.poll() is not None else 'EOF'
        r=json.loads(line)
        assert r["id"]==n,r
        return r["result"]
    assert "tools" in msg("initialize")["capabilities"]
    tools={t["name"]:t for t in msg("tools/list")["tools"]}
    assert len(tools)==87
    if len(sys.argv)>2:
        import re
        source=Path(sys.argv[2])/"src"/"automation"
        registry="\n".join((source/p).read_text("utf-8-sig") for p in ("automation_tools.cpp","application_tools.cpp"))
        expected=set(re.findall(r'"([a-z_]+\.[a-z_]+)"',registry))
        expected={n for n in expected if not n.endswith(".h")}
        assert expected==set(tools),expected.symmetric_difference(tools)
        print("87 registered tool names match",flush=True)
    passed=set()
    def raw(name,args,fail=False):
        r=msg("tools/call",dict(name=name,arguments=args))
        assert r.get("isError")==fail,(name,r)
        if not fail:
            passed.add(name)
            if name=="attachments.preview":
                return next(c for c in r["content"] if c["type"]=="image")
        return r.get("structuredContent")
    def run(method,fail=False,**args):
        fields=tools[method]["inputSchema"]["properties"]
        if "workspaceId" in fields:args.setdefault("workspaceId",space)
        if "requestId" in fields:args.setdefault("requestId",run("operations.new_request")["requestId"])
        return raw(method,args,fail)
    space=run("workspaces.list")["workspaces"][0]["workspaceId"]
    for name in tools:raw(name,{"unexpectedKey":True},True)
    col=run("workspace.overview")["columns"][0]["id"]
    req=run("operations.new_request")["requestId"]
    p=dict(requestId=req,title="自动测试",columnId=col)
    key=run("tasks.create",**p)["id"]
    assert run("tasks.create",**p)["id"]==key
    run("tasks.create",True,**(p|dict(title="冲突")))
    run("tasks.update",True,id=key,field="title",value="变更",expected={"title":"旧值"})
    run("tasks.update",id=key,field="tags",value="设计，验收")
    owner=run("workspace.overview")["members"][0]["id"]
    run("tasks.update",True,id=key,field="ownerId",value="non-member")
    run("tasks.update",id=key,field="ownerId",value=owner)
    assert run("tasks.get",id=key)["ownerId"]==owner
    dest=run("columns.save",name="验收",color="#abcdef",position=0,defaultCompleted=True)["id"]
    run("tasks.move",id=key,columnId=dest)
    assert run("tasks.get",id=key)["completed"]
    run("columns.complete",id=dest,completed=False)
    run("columns.get",id=dest)
    run("columns.sort",id=dest)
    copied=run("tasks.copy",id=key)["id"]
    run("tasks.update",id=copied,field="completed",value=True)
    run("columns.trash_completed",id=dest)
    assert copied in [t["id"] for t in run("tasks.list",deleted=True)["items"]]
    run("tasks.purge",id=copied,confirmDelete=True)
    run("columns.delete",id=dest,targetId=col)
    assert run("tasks.get",id=key)["columnId"]==col
    assert run("tasks.list",query="自动测试")["items"][0]["id"]==key
    ck=run("checks.add",id=key,text="检查")["itemId"]
    run("checks.set_checked",id=key,itemId=ck,checked=True)
    assert run("tasks.items",id=key,kind="checks")["items"][0]["checked"]
    run("checks.delete",id=key,itemId=ck)
    ct=run("comments.add",id=key,text="讨论")["itemId"]
    run("comments.delete",id=key,itemId=ct)
    run("markers.save",markers=[dict(name="重点",color="#ae3077")])
    f=tmp/"文档.txt";f.write_bytes(b"one")
    run("attachments.add",id=key,paths=[str(f)])
    a=run("attachments.list")["items"][0]
    fid=a["id"]
    assert run("attachments.get",id=fid)["taskId"]==key
    assert base64.b64decode(run("attachments.read",id=fid)["data"])==b"one"
    work=tmp/"data"/"working"/fid/f.name
    work.parent.mkdir(parents=True,exist_ok=True)
    work.write_bytes(b"two")
    run("attachments.publish",id=fid)
    run("attachment_versions.restore",id=fid,versionId=a["versionId"])
    assert base64.b64decode(run("attachments.read",id=fid)["data"])==b"one"
    run("storage.migrate_attachments",parent=str(tmp))
    save=tmp/"另存.txt"
    run("attachments.prepare",id=fid,fileAction="save",target=str(save))
    assert save.read_bytes()==b"one"
    run("attachments.remove",id=fid)
    run("attachments.purge",True,id=fid,confirmDelete=False)
    run("attachments.restore",id=fid)
    assert run("activities.list")["items"]
    run("logs.read")
    run("logs.export",target=str(tmp/"诊断.json"))
    rule=run("workspace_settings.get")["settings"]
    run("workspace_settings.update",settings=rule)
    run("maintenance.cleanup",True,manual=True,kind="trash",confirmDelete=False)
    run("maintenance.cleanup",manual=False,kind="trash")
    b=tmp/"备份"
    run("workspace.backup",target=str(b))
    run("tasks.trash",id=key)
    run("tasks.purge",True,id=key,confirmDelete=False)
    run("tasks.restore",id=key,columnId=col)
    discard=run("workspace.read_backup",source=str(b))["restore"]
    run("workspace.close_restore",restoreId=discard["restoreId"])
    run("workspace.preview_restore",True,mode="replace",restoreId=discard["restoreId"])
    restore=run("workspace.read_backup",source=str(b))["restore"]
    rid=restore["restoreId"]
    restore=run("workspace.preview_restore",mode="replace",restoreId=rid)
    args=dict(mode="replace",restoreId=rid,choices={},fingerprint=restore["fingerprint"])
    run("workspace.restore_backup",True,**args)
    run("workspace.restore_backup",confirmReplace=True,**args)
    # Construct a minimal two-sheet workbook from scratch so no Office installation is needed.
    from zipfile import ZipFile, ZIP_DEFLATED
    book=tmp/"两张表.xlsx"
    sheets="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    rel="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    with ZipFile(book,"w",compression=ZIP_DEFLATED) as z:
        z.writestr("xl/workbook.xml",f'<workbook xmlns="{sheets}" xmlns:r="{rel}"><sheets><sheet name="说明" sheetId="1" r:id="rId1"/><sheet name="任务" sheetId="2" r:id="rId2"/></sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels",'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'+''.join(f'<Relationship Id="rId{i}" Type="{rel}/worksheet" Target="worksheets/sheet{i}.xml"/>' for i in [1,2])+'</Relationships>')
        for i in [1,2]:
            z.writestr(f"xl/worksheets/sheet{i}.xml",f'<worksheet xmlns="{sheets}"><sheetData>'+''.join(f'<row r="{j}"><c r="A{j}" t="inlineStr"><is><t>{v}</t></is></c></row>' for j,v in enumerate(["标题","表格任务","表格任务"],1))+'</sheetData></worksheet>')
    imp=str(uuid.uuid4())
    info=run("imports.read",importId=imp,path=str(book),columnId=col,sheet=1)
    assert info["sheets"]==["说明","任务"]
    run("imports.assign_files",importId=imp,row=2,paths=[str(f)])
    preview=run("imports.preview",importId=imp,plan=info["plan"])
    assert preview["accepted"]==1 and preview["errors"]==1 and preview["rows"][0]["files"]==1
    run("imports.export_errors",importId=imp,target=str(tmp/"错误.csv"))
    assert (tmp/"错误.csv").stat().st_size
    assert run("imports.stop",importId=imp)["cancelled"]==0
    assert run("operations.cancel",targetRequestId=req)["cancelled"]==0
    run("imports.close",importId=imp)
    gbk=tmp/"表格.tsv"
    gbk.write_bytes("标题\t标签\n表格任务\t中文".encode("gb18030"))
    imp=str(uuid.uuid4())
    info=run("imports.read",importId=imp,path=str(gbk),columnId=col)
    assert run("imports.preview",importId=imp,plan=info["plan"])["rows"][0]["title"]=="表格任务"
    run("imports.close",importId=imp)
    csv=tmp/"导入.csv";csv.write_text('标题,描述,标签\n'+''.join(f'事项{i},"a\nb","设计,验收"\n' for i in range(2000)),encoding="utf8")
    imp=str(uuid.uuid4())
    plan=run("imports.read",importId=imp,path=str(csv),columnId=col)["plan"]
    assert run("imports.preview",importId=imp,plan=plan)["accepted"]==2000
    run("imports.commit",importId=imp,plan=plan)
    assert run("workspace.overview")["count"]==2001
    assert run("app.status")["visible"]==False
    import struct,zlib
    def chunk(kind,data):
        return struct.pack(">I",len(data))+kind+data+struct.pack(">I",zlib.crc32(kind+data))
    png=tmp/"头像.png"
    png.write_bytes(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">2I5B",1,1,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(b"\0\x34\x56\xab"))+chunk(b"IEND",b""))
    run("attachments.add",id=key,paths=[str(png)])
    image=run("attachments.list",query="头像.png")["items"][0]["id"]
    assert base64.urlsafe_b64decode(run("attachments.preview",id=image)["data"]+"==").startswith(b"\x89PNG")
    run("attachments.remove",id=image)
    run("attachments.purge",id=image,confirmDelete=True)
    run("attachments.get",True,id=image)
    run("member.set_avatar",path=str(png))
    for _ in range(100):
        time.sleep(.04)
        status=run("app.status")
        if not status["busy"]:break
    assert (tmp/"data"/status["preferences"]["avatar"]).is_file()
    assert run("notes.list")["note"]["visible"]==False
    def settled():
        for _ in range(100):
            time.sleep(.08)
            status=run("app.status")
            if not status["busy"]:return status
        raise AssertionError("desktop operation timed out")
    run("note.set_visible",visible=True)
    for _ in range(20):
        if settled()["note"]["visible"]:break
    time.sleep(.5)
    assert settled()["note"]["visible"]
    # Empty selection from an older client resolves to the first actual state.
    run("note.configure",columnId="")
    first_column=run("workspace.overview")["columns"][0]["id"]
    assert settled()["note"]["columnId"]==first_column
    run("note.configure",columnId=col,pinned=False,edgeIsland=True)
    assert settled()["note"]["columnId"]==col
    run("note.set_bounds",x=18,y=265,width=405,height=308)
    time.sleep(.8)
    status=settled()
    assert status["note"]["bounds"]["x"]<=0,status["note"]
    assert not status["visible"]
    run("note.set_visible",visible=False)
    assert not settled()["note"]["visible"]
    run("note.set_visible",visible=True)
    time.sleep(.6)
    assert settled()["note"]["visible"]
    run("note.set_visible",visible=False)
    settled()
    run("note.set_shortcut",value="")
    settled()
    run("preferences.set",dark=True,memberName="验证成员")
    status=settled()
    assert status["dark"] and status["memberName"]=="验证成员"
    run("team.set_enabled",enabled=False)
    run("team.renew_certificate")
    run("team.cancel_join")
    run("team.join",True,code="invalid")
    run("team.invite",True)
    run("team.invitation",True)
    run("team.leave",True,teamId=str(uuid.uuid4()),confirmDelete=False)
    run("team.rotate_key",True,generation=0,confirm=False)
    run("team.revoke",True,key="not-a-key",confirm=False)
    run("team.retry_cleanup",True)
    run("updates.install",True,noticeId="missing",confirmInstall=False)
    run("updates.fetch",True)
    run("updates.acknowledge",True,noticeId="missing")
    run("app.set_space",space="personal")
    settled()
    run("app.set_visible",visible=True)
    run("app.control_window",state="normal")
    for page in ["活动记录","附件库","回收站","日志维护","设置","任务大厅"]:
        run("app.navigate",page=page)
        assert settled()["page"]==page
    run("app.open_task",id=key)
    settled()
    run("app.close_task")
    settled()
    run("app.quick_add")
    time.sleep(.3)
    print("stdio passed",n,"requests",flush=True)
    run("app.quit")
    app.wait(10);client.wait(10)
    assert app.returncode==0
    print("exit passed",len(passed),"tools with success responses. Remaining", sorted(set(tools)-passed))
finally:
    if app.poll() is None: app.terminate()

# Keep logs on failure. Only discard the isolated fixture after both processes exit.
if tmp.resolve(strict=True) != tmp or tmp.parent != fixture_root:
    raise RuntimeError("Unexpected test directory")
shutil.rmtree(tmp)
