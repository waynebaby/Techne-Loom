import unittest
from compare_conformance import Difference, compare

class ComparisonTests(unittest.TestCase):
    def test_id_values_may_change_but_references_must_correspond(self):
        expected={'wait':{'id':'a'},'resume':{'id':'a'},'other':{'id':'b'}}
        actual={'wait':{'id':'x'},'resume':{'id':'x'},'other':{'id':'y'}}
        compare(expected,actual,id_paths=['/wait/id','/resume/id','/other/id'])
        with self.assertRaisesRegex(Difference,'multiple expected IDs map to one actual ID'):
            compare(expected,{'wait':{'id':'x'},'resume':{'id':'x'},'other':{'id':'x'}},id_paths=['/wait/id','/resume/id','/other/id'])

    def test_array_order_and_false_null_are_not_normalized(self):
        with self.assertRaisesRegex(Difference,'values differ'):
            compare({'items':[1,2]},{'items':[2,1]})
        with self.assertRaisesRegex(Difference,'type differs'):
            compare({'enabled':False},{'enabled':None})

    def test_volatile_field_is_only_ignored_at_declared_path(self):
        compare({'time':'2026-01-01T00:00:00Z','value':3},{'time':'2026-01-02T00:00:00Z','value':3},volatile_paths=['/time'])
        with self.assertRaisesRegex(Difference,'values differ'):
            compare({'time':'a','nested':{'time':'b'}},{'time':'c','nested':{'time':'d'}},volatile_paths=['/time'])

if __name__=='__main__': unittest.main()
