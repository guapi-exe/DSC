import sys, csv, threading, json, tempfile, os, unittest
from pathlib import Path
from http.server import BaseHTTPRequestHandler, HTTPServer
from types import SimpleNamespace
from unittest.mock import patch
from contextlib import redirect_stdout
from io import StringIO
sys.path.insert(0,str(Path(__file__).resolve().parent))
import card_metrics as m

class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_GET(self):
        s=self.server
        s.log.append((self.path,self.headers.get('Authorization')))
        code=200
        if self.path=='/v1/health':
            info={'model':'t113-s3','ok':True,'deviceId':s.device,'capabilities':getattr(s,'caps',[])}
        else:
            if s.redirect:code=302
            info=s.rows.pop(0)
        body=json.dumps(info).encode()
        self.send_response(code)
        if code==302:self.send_header('Location','http://127.0.0.1:%d/other'%s.server_port)
        self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)

class Test(unittest.TestCase):
    def setUp(self):
        self.s=HTTPServer(('127.0.0.1',0),Handler);s=self.s
        self.addCleanup(s.server_close);self.addCleanup(s.shutdown)
        threading.Thread(target=s.serve_forever,daemon=True).start()
        s.log=[];s.device='expected';s.redirect=False
        s.rows=[{'window':32,'cards':{'one':{'samples':n,'frameSamples':n*2,'cacheHits':n*2,'cacheMisses':n,'luaP95Us':n+55},'none':{'samples':0},'old':{'samples':2,'cacheHits':2}}} for n in (4,6,1,1)]
        self.tmp=tempfile.TemporaryDirectory(dir=Path(__file__).parent);self.addCleanup(self.tmp.cleanup)
        self.args=SimpleNamespace(serial='mock',lan=None,out=Path(self.tmp.name)/'out',device_id='expected',count=4,interval=0,adb='mock')
        self.calls=[];self.owner='mock'
        def adb(args,*parts):
            self.calls.append(parts)
            if parts[0]=='tcp:0':return str(s.server_port)
            if parts[0]=='--list':return f'{self.owner} tcp:{s.server_port} tcp:17832'
        mock=patch.object(m,'adb',adb);mock.start();self.addCleanup(mock.stop)
    def run_tool(self):
        output=StringIO()
        with redirect_stdout(output):m.collect(self.args,'test-secret')
        self.assertNotIn('test-secret',output.getvalue())
        for p in self.args.out.rglob('*'):
            if p.is_file():self.assertNotIn(b'test-secret',p.read_bytes())
    def test_collection(self):
        self.run_tool();self.assertEqual(self.s.log,[('/v1/health',None),('/v1/cards/metrics','Bearer test-secret')]*4)
        self.assertEqual(self.calls[-1],('--remove',f'tcp:{self.s.server_port}'))
        with (self.args.out/'summary.csv').open(encoding='utf-8-sig') as f:rows=list(csv.DictReader(f))
        self.assertEqual([r['state'] for r in rows],['no_samples','no_new_lua','active','no_new_lua'])
        self.assertEqual(rows[2]['delta_samples'],'2');self.assertEqual(rows[2]['delta_hitRatePct'],'66.667');self.assertEqual(rows[2]['end_luaP95Us'],'61')
        self.assertEqual(rows[1]['delta_hitRatePct'],'');self.assertEqual(len(list(self.args.out.glob('snapshots/*.json'))),4)
    def test_wrong_device(self):
        self.s.device='different';self.owner='other'
        with self.assertRaises(m.Failure):self.run_tool()
        self.assertEqual(self.s.log,[('/v1/health',None)]);self.assertEqual(self.calls[-1],('--list',))
    def test_headless(self):
        self.s.caps=['simulator.headless']
        with self.assertRaises(m.Failure):self.run_tool()
        self.assertEqual(self.s.log,[('/v1/health',None)])
    def test_reflection(self):
        self.s.rows[0]['echo']='test-secret'
        with self.assertRaises(m.Failure):self.run_tool()
        self.assertEqual(list(self.args.out.glob('snapshots/*.json')),[])
    def test_redirect(self):
        self.s.redirect=True
        with self.assertRaises(m.Failure):self.run_tool()
        self.assertEqual(len(self.s.log),2);self.assertEqual(self.calls[-1][0],'--remove')
    def test_interrupt(self):
        with patch.object(m.time,'sleep',side_effect=KeyboardInterrupt),self.assertRaises(KeyboardInterrupt):self.run_tool()
        self.assertEqual(self.calls[-1][0],'--remove');self.assertIn('baseline_only',(self.args.out/'summary.csv').read_text(encoding='utf-8-sig'))
    def test_env_removed(self):
        with patch.dict(os.environ,{'DSC_PAIRING_TOKEN':'test-secret'}):
            self.assertEqual(m.credential(),'test-secret');self.assertNotIn('DSC_PAIRING_TOKEN',os.environ)

if __name__=='__main__':unittest.main()
