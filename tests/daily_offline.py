"""Daily search controls. Disposable vault only. Never start a network job."""
import tempfile
from pathlib import Path
from architecture_offline import bridge, example

with tempfile.TemporaryDirectory() as folder, bridge(example("qa_bridge","JOBDESK_QA_MCP_DIR"),Path(folder)) as call:
    before=call("state")
    data=call("daily_view")
    assert data and not data["rows"] and len(data["sites"])==23
    assert call("daily_control",action="pause")["ok"]
    assert call("daily_view")["paused"]
    assert call("daily_control",action="resume")["ok"]
    assert not call("daily_view")["paused"]
    assert call("daily_view")["stamp"]==""
    assert call("daily_detail",reject=True,id="no-job",stamp="")
    assert call("daily_add",reject=True,id="no-job",stamp="")
    assert before["jobs"]==call("state")["jobs"]
    assert before["files"]==call("state")["files"]
    print("PASS daily page, pause/resume, unknown records rejected, formal state unchanged")

